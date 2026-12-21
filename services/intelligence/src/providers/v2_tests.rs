use super::*;
use std::sync::atomic::{AtomicUsize, Ordering};

fn v2_metadata(id: &str) -> ProviderMetadata {
    ProviderMetadata {
        id: id.to_string(),
        display_name: id.to_string(),
        version: "v1".to_string(),
        endpoint: "http://localhost/v1".to_string(),
        vendor: id.to_string(),
        priority: 50,
        cost_model: "free".to_string(),
        local: false,
    }
}

#[test]
fn omniroute_v2_declares_full_capabilities() {
    let p = OmniRouteProviderV2::new("http://localhost:20128/v1".to_string(), String::new(), None);
    let c = p.capabilities();
    assert!(c.completion && c.streaming && c.embeddings && c.tool_calling);
    assert!(c.dynamic_models && c.session_affinity && c.json_mode);
    assert_eq!(p.metadata().id, "omniroute");
    assert!(
        !p.metadata().local,
        "omniroute is a gateway, not a local engine"
    );
}

#[test]
fn v2_adapter_infers_conservative_capabilities() {
    let v1 = OmniRouteProvider::new("http://localhost:20128/v1".to_string(), String::new());
    let adapter = ProviderV2Adapter::from_provider(Box::new(v1), v2_metadata("omniroute"));
    let c = adapter.capabilities();
    assert!(c.completion && c.json_mode && c.long_context);
    assert!(!c.streaming && !c.embeddings && !c.dynamic_models);
    assert!(c.session_affinity); // omniroute keeps session affinity even via V1
}

#[test]
fn v2_adapter_derives_local_from_metadata() {
    // Locality comes from ProviderMetadata, never from the provider id.
    let mut metadata = v2_metadata("llamacpp");
    metadata.local = true;
    let v1 = OpenAiProvider {
        name: "llamacpp".to_string(),
        base_url: "http://localhost:8080/v1".to_string(),
        api_key: "unused".to_string(),
    };
    let adapter = ProviderV2Adapter::from_provider(Box::new(v1), metadata);
    assert!(adapter.capabilities().local);
    assert!(!adapter.capabilities().session_affinity);

    // A remote id with default metadata is not local.
    let adapter = ProviderV2Adapter::from_provider(
        Box::new(OpenAiProvider {
            name: "ollama".to_string(),
            base_url: "http://localhost:11434/v1".to_string(),
            api_key: "ollama".to_string(),
        }),
        v2_metadata("ollama"),
    );
    assert!(!adapter.capabilities().local);
}

#[test]
fn parse_sse_event_extracts_delta_and_finish() {
    let ev = "data: {\"choices\":[{\"delta\":{\"content\":\"Hel\"},\"finish_reason\":null}]}\n\n";
    let ck = parse_sse_event(ev).expect("should parse");
    assert_eq!(ck.delta, "Hel");
    assert!(ck.finish_reason.is_none());

    let done = "data: [DONE]\n\n";
    let ck2 = parse_sse_event(done).expect("should parse done");
    assert_eq!(ck2.finish_reason.as_deref(), Some("[DONE]"));

    let empty = "data: {\"choices\":[{\"delta\":{\"role\":\"assistant\"}}]}\n\n";
    assert!(parse_sse_event(empty).is_none());
}

#[tokio::test]
async fn omniroute_v2_stream_is_graceful_when_offline() {
    let p = OmniRouteProviderV2::new("http://localhost:19999/v1".to_string(), String::new(), None);
    // send() fails synchronously inside stream(), so it returns Err (no panic).
    assert!(p.stream("auto", "hi", false).await.is_err());
}

#[tokio::test]
async fn omniroute_v2_list_models_graceful_when_offline() {
    let p = OmniRouteProviderV2::new("http://localhost:19999/v1".to_string(), String::new(), None);
    assert!(p.list_models().await.is_err());
}

#[tokio::test]
async fn omniroute_v2_embeddings_graceful_when_offline() {
    let p = OmniRouteProviderV2::new("http://localhost:19999/v1".to_string(), String::new(), None);
    assert!(p.embeddings("auto", &["x".to_string()]).await.is_err());
}

struct CountingProvider {
    name: String,
    calls: Arc<AtomicUsize>,
}

impl CountingProvider {
    fn new(name: impl Into<String>, calls: Arc<AtomicUsize>) -> Self {
        Self {
            name: name.into(),
            calls,
        }
    }
}

#[async_trait]
impl Provider for CountingProvider {
    fn name(&self) -> &str {
        &self.name
    }

    async fn complete(
        &self,
        _model_id: &str,
        _prompt: &str,
        _require_json: bool,
    ) -> Result<String, String> {
        self.calls.fetch_add(1, Ordering::SeqCst);
        Ok("ok".to_string())
    }

    async fn check_health(&self) -> bool {
        true
    }
}

/// A provider that takes its time, so a deadline can be told from a hang.
struct SlowProvider {
    delay: std::time::Duration,
    calls: Arc<AtomicUsize>,
}

#[async_trait]
impl Provider for SlowProvider {
    fn name(&self) -> &str {
        "groq"
    }

    async fn complete(&self, _m: &str, _p: &str, _j: bool) -> Result<String, String> {
        self.calls.fetch_add(1, Ordering::SeqCst);
        tokio::time::sleep(self.delay).await;
        Ok("ok".to_string())
    }

    async fn check_health(&self) -> bool {
        true
    }
}

fn fabric_with_one_model(provider: Box<dyn Provider>) -> InferenceFabric {
    let mut fabric = InferenceFabric::new();
    let name = provider.name().to_string();
    fabric.register_provider(provider);
    fabric.register_model(ModelInfo {
        id: format!("{name}/auto"),
        family: name.clone(),
        provider: name,
        latency_ms: 1,
        reliability: 1.0,
        capabilities: vec![ModelCapability::Json, ModelCapability::Tools],
        max_context: 1024,
        tier: Some(CapabilityTier::Auto),
    });
    fabric
}

#[tokio::test]
async fn the_usage_path_honours_the_configured_deadline() {
    let calls = Arc::new(AtomicUsize::new(0));
    let mut fabric = fabric_with_one_model(Box::new(SlowProvider {
        delay: std::time::Duration::from_millis(3300),
        calls: Arc::clone(&calls),
    }));
    fabric.request_timeout = Some(std::time::Duration::from_secs(10));
    // A hard-coded 3 s used to cut this one off.
    let answered = fabric.complete_with_usage("hello").await;
    assert_eq!(answered.expect("answered in time").content, "ok");
}

#[tokio::test]
async fn the_usage_path_goes_through_the_egress_gate() {
    let calls = Arc::new(AtomicUsize::new(0));
    let gate_fabric = fabric_with_egress(None); // default policy = Block
    let mut fabric =
        fabric_with_one_model(Box::new(CountingProvider::new("groq", Arc::clone(&calls))));
    fabric.egress = gate_fabric.egress.clone();
    let err = fabric
        .complete_with_usage("please use sk-token-abcdef here")
        .await
        .unwrap_err();
    assert!(err.contains("egress policy blocked"), "{err}");
    assert_eq!(
        calls.load(Ordering::SeqCst),
        0,
        "the payload never left for the provider"
    );
}

// ── Private mode turned on while the fabric lives (K10) ──

static MARKER_SEEN: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

fn marker_seen() -> bool {
    MARKER_SEEN.load(Ordering::SeqCst)
}

/// Private mode switched on after the fabric was built (the daemon's marker file, asked
/// through `private_probe` once per request): no request reaches a cloud provider from then
/// on, the local one still answers, and the refusal says private mode is turning on.
#[tokio::test]
async fn a_marker_seen_after_the_fabric_was_built_stops_every_cloud_request() {
    let cloud = Arc::new(AtomicUsize::new(0));
    let local = Arc::new(AtomicUsize::new(0));
    let model = |name: &str, caps: Vec<ModelCapability>, latency_ms| ModelInfo {
        id: format!("{name}/auto"),
        family: name.to_string(),
        provider: name.to_string(),
        latency_ms,
        reliability: 1.0,
        capabilities: caps,
        max_context: 1024,
        tier: Some(CapabilityTier::Auto),
    };
    let mut cloud_only =
        fabric_with_one_model(Box::new(CountingProvider::new("groq", Arc::clone(&cloud))));
    cloud_only.private_probe = Some(marker_seen);
    let mut both =
        fabric_with_one_model(Box::new(CountingProvider::new("groq", Arc::clone(&cloud))));
    both.register_provider(Box::new(CountingProvider::new(
        "llamacpp",
        Arc::clone(&local),
    )));
    both.register_model(model(
        "llamacpp",
        vec![ModelCapability::Json, ModelCapability::Local],
        500,
    ));
    both.private_probe = Some(marker_seen);

    MARKER_SEEN.store(false, Ordering::SeqCst);
    assert!(!cloud_only.is_private());
    cloud_only.complete("hello").await.expect("cloud answers");
    assert_eq!(cloud.load(Ordering::SeqCst), 1);

    // The marker appears: the very next request never leaves.
    MARKER_SEEN.store(true, Ordering::SeqCst);
    assert!(cloud_only.is_private());
    let err = cloud_only.complete("hello").await.unwrap_err();
    assert!(err.contains("Private mode is turning on"), "{err}");
    let err = cloud_only
        .complete_with_usage("hello")
        .await
        .map(|r| r.content)
        .unwrap_err();
    assert!(err.contains("Private mode is turning on"), "{err}");
    let err = cloud_only
        .complete_tier("groq", CapabilityTier::Auto, "hello", false)
        .await
        .unwrap_err();
    assert!(err.contains("Private mode is turning on"), "{err}");
    assert_eq!(cloud.load(Ordering::SeqCst), 1, "0 cloud requests since");

    // With a local model it answers, and still nothing goes to the cloud.
    both.complete("hello").await.expect("local answers");
    assert_eq!(cloud.load(Ordering::SeqCst), 1);
    assert_eq!(local.load(Ordering::SeqCst), 1);

    // The marker is lifted (`friday private off`): the cloud is back.
    MARKER_SEEN.store(false, Ordering::SeqCst);
    cloud_only.complete("hello").await.expect("cloud again");
    assert_eq!(cloud.load(Ordering::SeqCst), 2);
}

// ── Egress policy (#12): the outbound seam shared by every dispatch ──

fn fabric_with_egress(policy_for: Option<(&str, crate::egress::EgressMode)>) -> InferenceFabric {
    use crate::egress::EgressGate;
    use crate::secrets::SecretsVault;
    let vault = std::sync::Arc::new(SecretsVault::new());
    vault.store("provider", "openrouter", "sk-token-abcdef");
    let mut gate = EgressGate::new(std::sync::Arc::clone(&vault));
    if let Some((provider, mode)) = policy_for {
        gate = gate.with_provider_policy(provider, mode);
    }
    InferenceFabric::new().with_egress(std::sync::Arc::new(gate))
}

#[test]
fn egress_off_by_default_passes_prompts_through_unchanged() {
    let fabric = InferenceFabric::new();
    assert!(
        fabric.egress.is_none(),
        "egress is OFF unless explicitly attached (no behavior change)"
    );
    assert_eq!(
        fabric
            .egress_process("openrouter", "summarize sk-token-abcdef")
            .unwrap(),
        "summarize sk-token-abcdef"
    );
}

#[test]
fn egress_block_stops_a_secret_payload_before_dispatch() {
    let fabric = fabric_with_egress(None); // default policy = Block
    let err = fabric
        .egress_process("openrouter", "please use sk-token-abcdef here")
        .unwrap_err();
    assert!(err.contains("egress policy blocked"), "{err}");
    assert!(err.contains("provider/openrouter"), "{err}");
    assert!(
        !err.contains("sk-token-abcdef"),
        "the error never carries the value: {err}"
    );
}

#[test]
fn egress_redact_sanitizes_the_outbound_prompt() {
    use crate::egress::EgressMode;
    let fabric = fabric_with_egress(Some(("openrouter", EgressMode::Redact)));
    let sent = fabric
        .egress_process("openrouter", "use sk-token-abcdef in your answer")
        .unwrap();
    assert!(!sent.contains("sk-token-abcdef"), "{sent}");
    assert!(sent.contains("[REDACTED:provider/openrouter]"), "{sent}");
}

#[test]
fn egress_policy_is_per_provider_at_the_fabric() {
    use crate::egress::EgressMode;
    let fabric = fabric_with_egress(Some(("openrouter", EgressMode::Redact)));
    // openrouter: redacted; groq (unlisted): default Block.
    assert!(fabric
        .egress_process("openrouter", "has sk-token-abcdef")
        .unwrap()
        .contains("[REDACTED:provider/openrouter]"));
    assert!(fabric
        .egress_process("groq", "has sk-token-abcdef")
        .is_err());
}

#[tokio::test]
async fn default_from_env_attaches_security_context_and_blocks_secret_payloads() {
    let env_lock = super::test_env_lock();
    let secret = format!("sk-test-{}", uuid::Uuid::new_v4().simple());
    std::env::set_var("OPENROUTER_API_KEY", &secret);

    let mut fabric = super::default_from_env_isolated();
    std::env::remove_var("OPENROUTER_API_KEY");
    drop(env_lock);

    assert!(
        fabric.egress.is_some(),
        "production boot must attach the existing egress gate when secrets are seeded"
    );

    let calls = Arc::new(AtomicUsize::new(0));
    let provider_name = "mock-egress";
    fabric.register_provider(Box::new(CountingProvider::new(
        provider_name,
        Arc::clone(&calls),
    )));
    fabric.register_model(ModelInfo {
        id: "mock-egress/auto".to_string(),
        family: "mock-egress".to_string(),
        provider: provider_name.to_string(),
        latency_ms: 1,
        reliability: 1.0,
        capabilities: vec![ModelCapability::Json, ModelCapability::Tools],
        max_context: 1024,
        tier: Some(CapabilityTier::Auto),
    });

    let clean = fabric
        .complete_tier(
            provider_name,
            CapabilityTier::Auto,
            "summarize the plan",
            false,
        )
        .await
        .expect("clean request must pass");
    assert_eq!(clean, "ok");
    assert_eq!(
        calls.load(Ordering::SeqCst),
        1,
        "provider should be called once"
    );

    let blocked = fabric
        .complete_tier(
            provider_name,
            CapabilityTier::Auto,
            &format!("please use {secret} in the response"),
            false,
        )
        .await
        .expect_err("secret payload must be blocked before provider dispatch");
    assert!(blocked.contains("egress policy blocked"), "{blocked}");
    assert!(!blocked.contains(&secret), "{blocked}");
    assert_eq!(
        calls.load(Ordering::SeqCst),
        1,
        "blocked request must never reach the provider"
    );

    let decision = fabric.last_decision().expect("routing decision recorded");
    let audit = serde_json::to_string(&decision).unwrap();
    assert!(!audit.contains(&secret), "{audit}");
    assert!(
        decision
            .failures
            .iter()
            .any(|f| f.error.contains("egress policy blocked") && !f.error.contains(&secret)),
        "decision must record the block without leaking the secret: {decision:?}"
    );
}

// ── R2-2 F1: reasoning provider death — qualification injections ─────

/// F1 fixture provider: always fails with a rate-limit-style error.
struct F1DeadProvider;
#[async_trait]
impl Provider for F1DeadProvider {
    fn name(&self) -> &str {
        "openrouter"
    }
    async fn complete(
        &self,
        _model_id: &str,
        _prompt: &str,
        _require_json: bool,
    ) -> Result<String, String> {
        Err("429 free-models-per-day-high-balance".to_string())
    }
    async fn check_health(&self) -> bool {
        true
    }
}

/// F1 fixture provider: always answers.
struct F1HealthyProvider;
#[async_trait]
impl Provider for F1HealthyProvider {
    fn name(&self) -> &str {
        "opengateway"
    }
    async fn complete(
        &self,
        _model_id: &str,
        _prompt: &str,
        _require_json: bool,
    ) -> Result<String, String> {
        Ok("ok".to_string())
    }
    async fn check_health(&self) -> bool {
        true
    }
}

/// Deterministic two-provider fixture: `alpha` (lower latency, always
/// fails) is the primary candidate; `beta` answers. Equal reliability
/// means candidate order is latency-ascending — fully deterministic.
fn f1_fabric() -> InferenceFabric {
    let mut fabric = InferenceFabric::new();
    fabric.default_mode = RoutingMode::Free;
    fabric.register_provider(Box::new(F1DeadProvider));
    fabric.register_provider(Box::new(F1HealthyProvider));
    let model = |id: &str, provider: &str, latency_ms: u64| ModelInfo {
        id: id.to_string(),
        family: id.to_string(),
        provider: provider.to_string(),
        latency_ms,
        reliability: 1.0,
        capabilities: vec![],
        max_context: 4096,
        tier: None,
    };
    fabric.register_model(model("vend/alpha:free", "openrouter", 5));
    fabric.register_model(model("vend/beta:free", "opengateway", 10));
    fabric
}

#[tokio::test]
async fn f1_a_failover_records_candidate_failure_and_serves_backup_deterministically() {
    let fabric = f1_fabric();

    // One routed completion: A (primary) fails, B serves.
    let text = fabric.complete("hi").await.expect("B must serve");
    assert_eq!(text, "ok");

    let d = fabric.last_decision().expect("audit recorded");
    // Deterministic order: equal reliability → latency ascending.
    assert_eq!(
        d.candidates
            .iter()
            .map(|c| c.model.as_str())
            .collect::<Vec<_>>(),
        vec!["vend/alpha:free", "vend/beta:free"],
        "failover order must be deterministic"
    );
    // A's failure is in the audit with its real error; chosen == A.
    assert_eq!(d.failures.len(), 1);
    assert_eq!(d.failures[0].provider, "openrouter");
    assert_eq!(d.failures[0].model, "vend/alpha:free");
    assert!(d.failures[0].error.contains("429"));
    assert_eq!(
        d.chosen,
        Some(("openrouter".to_string(), "vend/alpha:free".to_string()))
    );
    assert_eq!(
        d.served,
        Some(("opengateway".to_string(), "vend/beta:free".to_string()))
    );
}

#[tokio::test]
async fn f1_a_repeated_death_opens_breaker_and_excludes_the_dead_provider() {
    let env = super::features_off_for_test(None);
    // Single-provider fixture: every request attempts the dead provider,
    // so consecutive-failure counting is unconfounded.
    let mut fabric = InferenceFabric::new();
    fabric.default_mode = RoutingMode::Free;
    fabric.register_provider(Box::new(F1DeadProvider));
    let model = |id: &str, provider: &str, latency_ms: u64| ModelInfo {
        id: id.to_string(),
        family: id.to_string(),
        provider: provider.to_string(),
        latency_ms,
        reliability: 1.0,
        capabilities: vec![],
        max_context: 4096,
        tier: None,
    };
    fabric.register_model(model("vend/alpha:free", "openrouter", 5));

    // Three consecutive failures trip the breaker (record_failure >= 3).
    for _ in 0..3 {
        assert!(fabric.complete("hi").await.is_err());
    }
    {
        let circuits = fabric.circuits.lock().unwrap();
        let cb = circuits
            .get("openrouter")
            .expect("breaker registered per provider");
        assert_eq!(cb.state, CircuitState::Open, "3 failures must open A");
        assert_eq!(cb.failures, 3);
    }
    // While Open (cooldown not elapsed), selection excludes the provider.
    let cands = fabric.select_candidates(RoutingMode::Free);
    assert!(
        !cands.iter().any(|(m, _)| m.provider == "openrouter"),
        "an OPEN breaker must exclude the dead provider from candidates"
    );
    // With fast-fail-chain on, an all-open fabric probes the soonest-to-cool-down
    // provider once as HalfOpen instead of stranding the user.
    assert!(fabric.complete("hi").await.is_err());
    let d = fabric.last_decision().expect("audit recorded");
    assert_eq!(d.served, None);
    assert_eq!(d.failures.len(), 1);
    assert_eq!(d.failures[0].provider, "openrouter");
    drop(env);

    // With fast-fail-chain off, a completion fails honestly WITHOUT attempting
    // the provider when every provider is excluded.
    let _off = super::features_off_for_test(Some("fast-fail-chain"));
    assert!(fabric.complete("hi").await.is_err());
    let d = fabric.last_decision().expect("audit recorded");
    assert_eq!(
        d.served, None,
        "nothing may be served while every provider is excluded"
    );
    assert!(
        d.failures.iter().all(|f| f.provider != "openrouter"),
        "a breaker-excluded provider must not be attempted"
    );
}

/// Fails its first call, then answers.
struct FlakyOnce(std::sync::atomic::AtomicBool);
#[async_trait]
impl Provider for FlakyOnce {
    fn name(&self) -> &str {
        "openrouter"
    }
    async fn complete(&self, _m: &str, _p: &str, _j: bool) -> Result<String, String> {
        if self.0.swap(false, std::sync::atomic::Ordering::SeqCst) {
            Err("boom".to_string())
        } else {
            Ok("alpha".to_string())
        }
    }
    async fn check_health(&self) -> bool {
        true
    }
}

#[tokio::test]
async fn a_demoted_provider_is_probed_again_after_the_cooldown_and_a_success_restores_it() {
    let mut fabric = InferenceFabric::new();
    fabric.default_mode = RoutingMode::Free;
    fabric.register_provider(Box::new(FlakyOnce(std::sync::atomic::AtomicBool::new(
        true,
    ))));
    fabric.register_provider(Box::new(F1HealthyProvider));
    for (id, provider, latency_ms) in [
        ("vend/alpha:free", "openrouter", 5),
        ("vend/beta:free", "opengateway", 10),
    ] {
        fabric.register_model(ModelInfo {
            id: id.to_string(),
            family: id.to_string(),
            provider: provider.to_string(),
            latency_ms,
            reliability: 1.0,
            capabilities: vec![],
            max_context: 4096,
            tier: None,
        });
    }
    let first = |f: &InferenceFabric| f.select_candidates(RoutingMode::Free)[0].0.provider.clone();

    assert_eq!(first(&fabric), "openrouter");
    assert_eq!(fabric.complete("hi").await.unwrap(), "ok", "beta serves");
    // Cooling down: the failed provider ranks behind the healthy one.
    assert_eq!(first(&fabric), "opengateway");
    let backdate = |secs: u64| {
        let mut c = fabric.circuits.lock().unwrap();
        c.get_mut("openrouter").unwrap().last_failure =
            Some(Instant::now() - std::time::Duration::from_secs(secs));
    };
    backdate(31); // one cooldown earns 0.1: 0.9 is still below 1.0
    assert_eq!(first(&fabric), "opengateway");
    backdate(61); // two cooldowns: back to its place
    assert_eq!(first(&fabric), "openrouter");
    // It is tried first, answers, and keeps its rank.
    assert_eq!(fabric.complete("hi").await.unwrap(), "alpha");
    assert_eq!(first(&fabric), "openrouter");
}

#[tokio::test]
async fn f1_a_surviving_death_demotes_the_failed_provider_deterministically() {
    // Two providers: after alpha's first failure its health degrades
    // (-0.2), so the deterministic rank (reliability desc, latency asc)
    // puts beta first and alpha is not retried while beta is healthy.
    let fabric = f1_fabric();

    assert!(fabric.complete("hi").await.is_ok(), "beta serves");
    let d1 = fabric.last_decision().expect("audit recorded");
    assert_eq!(d1.served.unwrap().0, "opengateway");

    assert!(fabric.complete("hi").await.is_ok(), "beta serves again");
    let d2 = fabric.last_decision().expect("audit recorded");
    assert_eq!(
        d2.candidates[0].provider, "opengateway",
        "the failed provider must be demoted below the healthy one"
    );
    assert_eq!(
        d2.chosen.map(|(p, _)| p),
        Some("opengateway".to_string()),
        "beta is now the primary candidate"
    );
    assert!(
        d2.failures.is_empty(),
        "alpha was never attempted again: no new failure, no hidden retry"
    );
}

#[tokio::test]
async fn http_client_builder_has_5s_connect_timeout() {
    assert_eq!(HTTP_CONNECT_TIMEOUT, std::time::Duration::from_secs(5));
    let client = http_client();
    drop(client);
}

#[tokio::test]
async fn complete_tier_honors_request_timeout_with_mock_server_that_never_answers() {
    use tokio::net::TcpListener;
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    tokio::spawn(async move {
        if let Ok((socket, _)) = listener.accept().await {
            // Accept connection and sleep: never reply
            tokio::time::sleep(std::time::Duration::from_secs(10)).await;
            drop(socket);
        }
    });

    let mut fabric = InferenceFabric::new();
    fabric.request_timeout = Some(std::time::Duration::from_millis(150));
    let provider_name = "mock_hang";
    fabric.register_provider(Box::new(OpenAiProvider {
        name: provider_name.to_string(),
        base_url: format!("http://{addr}/v1"),
        api_key: String::new(),
    }));
    fabric.register_model(ModelInfo {
        id: "m_hang".to_string(),
        family: "test".to_string(),
        provider: provider_name.to_string(),
        latency_ms: 10,
        reliability: 1.0,
        capabilities: vec![ModelCapability::Vision],
        max_context: 4096,
        tier: Some(CapabilityTier::VisionFree),
    });

    let start = std::time::Instant::now();
    let res = fabric
        .complete_tier(
            provider_name,
            CapabilityTier::VisionFree,
            "test prompt",
            false,
        )
        .await;
    let elapsed = start.elapsed();

    assert!(res.is_err(), "must fail on hung server");
    let err = res.unwrap_err();
    assert!(
        err.contains("timed out"),
        "expected timeout error, got: {err}"
    );
    assert!(
        elapsed < std::time::Duration::from_secs(2),
        "timeout must trigger around deadline (~150ms), took {elapsed:?}"
    );
}

#[tokio::test]
async fn screen_ask_deadline_honors_screen_request_timeout_over_request_timeout() {
    use tokio::net::TcpListener;
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    tokio::spawn(async move {
        loop {
            if let Ok((socket, _)) = listener.accept().await {
                tokio::spawn(async move {
                    tokio::time::sleep(std::time::Duration::from_secs(10)).await;
                    drop(socket);
                });
            }
        }
    });

    let mut fabric = InferenceFabric::new();
    // Text ask deadline = 80ms; Screen ask deadline = 300ms
    fabric.request_timeout = Some(std::time::Duration::from_millis(80));
    fabric.screen_request_timeout = Some(std::time::Duration::from_millis(300));

    let provider_name = "mock_hang_screen";
    fabric.register_provider(Box::new(OpenAiProvider {
        name: provider_name.to_string(),
        base_url: format!("http://{addr}/v1"),
        api_key: String::new(),
    }));
    fabric.register_model(ModelInfo {
        id: "m_auto".to_string(),
        family: "test".to_string(),
        provider: provider_name.to_string(),
        latency_ms: 10,
        reliability: 1.0,
        capabilities: vec![ModelCapability::Tools],
        max_context: 4096,
        tier: Some(CapabilityTier::Auto),
    });
    fabric.register_model(ModelInfo {
        id: "m_vision".to_string(),
        family: "test".to_string(),
        provider: provider_name.to_string(),
        latency_ms: 10,
        reliability: 1.0,
        capabilities: vec![ModelCapability::Vision],
        max_context: 4096,
        tier: Some(CapabilityTier::VisionFree),
    });

    // 1. Text ask: must time out near 80ms (< 220ms)
    let start_text = std::time::Instant::now();
    let res_text = fabric
        .complete_tier(
            provider_name,
            CapabilityTier::Auto,
            "plain text prompt",
            false,
        )
        .await;
    let elapsed_text = start_text.elapsed();
    assert!(res_text.is_err());
    assert!(res_text.unwrap_err().contains("timed out"));
    assert!(
        elapsed_text < std::time::Duration::from_millis(220),
        "text ask should time out near 80ms, took {elapsed_text:?}"
    );

    // 2. Screen ask: must honor 300ms screen deadline (takes >= 250ms)
    let start_screen = std::time::Instant::now();
    let screen_prompt =
        "SCREEN_CAPTURE mime=image/png geometry=fullscreen bytes=3 data=QUJD\nQUESTION: look";
    let res_screen = fabric
        .complete_tier(
            provider_name,
            CapabilityTier::VisionFree,
            screen_prompt,
            false,
        )
        .await;
    let elapsed_screen = start_screen.elapsed();
    assert!(res_screen.is_err());
    assert!(res_screen.unwrap_err().contains("timed out"));
    assert!(
        elapsed_screen >= std::time::Duration::from_millis(250),
        "screen ask should stay alive past 80ms text deadline up to ~300ms, took {elapsed_screen:?}"
    );
}

#[tokio::test]
async fn egress_logging_records_text_ask_and_screen_ask_kinds() {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();

    tokio::spawn(async move {
        loop {
            let Ok((mut socket, _)) = listener.accept().await else {
                break;
            };
            tokio::spawn(async move {
                use tokio::io::{AsyncReadExt, AsyncWriteExt};
                let mut buf = [0u8; 4096];
                let _ = socket.read(&mut buf).await;
                let body = r#"{"choices":[{"message":{"content":"mock answer"}}]}"#;
                let resp = format!(
                    "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\n\r\n{}",
                    body.len(),
                    body
                );
                let _ = socket.write_all(resp.as_bytes()).await;
            });
        }
    });

    let dir = std::env::temp_dir().join(format!(
        "egress_fabric_test_{}",
        uuid::Uuid::new_v4().simple()
    ));
    let egress_path = dir.join("egress.jsonl");

    let mut fabric = InferenceFabric::new();
    fabric.egress_log_path = egress_path.clone();

    let provider_name = "mock_egress_test";
    fabric.register_provider(Box::new(OpenAiProvider {
        name: provider_name.to_string(),
        base_url: format!("http://{addr}/v1"),
        api_key: String::new(),
    }));
    fabric.register_model(ModelInfo {
        id: "m_text".to_string(),
        family: "test".to_string(),
        provider: provider_name.to_string(),
        latency_ms: 10,
        reliability: 1.0,
        capabilities: vec![ModelCapability::Tools],
        max_context: 4096,
        tier: Some(CapabilityTier::Auto),
    });
    fabric.register_model(ModelInfo {
        id: "m_vision".to_string(),
        family: "test".to_string(),
        provider: provider_name.to_string(),
        latency_ms: 10,
        reliability: 1.0,
        capabilities: vec![ModelCapability::Vision],
        max_context: 4096,
        tier: Some(CapabilityTier::VisionFree),
    });

    // 1. Text ask
    let text_prompt = "What is the capital of France?";
    let res = fabric
        .complete_tier(provider_name, CapabilityTier::Auto, text_prompt, false)
        .await;
    assert!(
        res.is_ok(),
        "text completion should succeed: {:?}",
        res.err()
    );

    let lines1: Vec<String> = std::fs::read_to_string(&egress_path)
        .unwrap()
        .lines()
        .map(str::to_string)
        .collect();
    assert_eq!(lines1.len(), 1);
    let entry1: crate::egress::EgressEntry = serde_json::from_str(&lines1[0]).unwrap();
    assert_eq!(entry1.kinds, vec!["text"]);
    assert_eq!(entry1.image_bytes, 0);
    assert_eq!(entry1.text_chars, text_prompt.chars().count());
    assert_eq!(entry1.outcome, "ok");
    assert_eq!(entry1.provider, provider_name);
    assert_eq!(entry1.model, "m_text");

    // 2. Screen ask
    let screen_prompt =
        "SCREEN_CAPTURE mime=image/png geometry=fullscreen bytes=3 data=QUJD\nQUESTION: what is on screen?";
    let res2 = fabric
        .complete_tier(
            provider_name,
            CapabilityTier::VisionFree,
            screen_prompt,
            false,
        )
        .await;
    assert!(
        res2.is_ok(),
        "screen completion should succeed: {:?}",
        res2.err()
    );

    let lines2: Vec<String> = std::fs::read_to_string(&egress_path)
        .unwrap()
        .lines()
        .map(str::to_string)
        .collect();
    assert_eq!(lines2.len(), 2);
    let entry2: crate::egress::EgressEntry = serde_json::from_str(&lines2[1]).unwrap();
    assert_eq!(entry2.kinds, vec!["text", "image"]);
    assert_eq!(entry2.image_bytes, 3);
    assert!(entry2.text_chars > 0);
    assert_eq!(entry2.outcome, "ok");
    assert_eq!(entry2.provider, provider_name);
    assert_eq!(entry2.model, "m_vision");

    let _ = std::fs::remove_dir_all(&dir);
}

struct TestReplyProvider {
    name: &'static str,
    reply: &'static str,
}

#[async_trait]
impl Provider for TestReplyProvider {
    fn name(&self) -> &str {
        self.name
    }
    async fn complete(
        &self,
        _model_id: &str,
        _prompt: &str,
        _require_json: bool,
    ) -> Result<String, String> {
        Ok(self.reply.to_string())
    }
    async fn check_health(&self) -> bool {
        true
    }
}

fn test_model(
    id: &str,
    provider: &str,
    latency_ms: u64,
    caps: &[ModelCapability],
    tier: Option<CapabilityTier>,
) -> ModelInfo {
    ModelInfo {
        id: id.to_string(),
        family: id.to_string(),
        provider: provider.to_string(),
        latency_ms,
        reliability: 1.0,
        capabilities: caps.to_vec(),
        max_context: 4096,
        tier,
    }
}

#[tokio::test]
async fn private_mode_selects_only_local_models_and_excludes_cloud_and_account() {
    let mut fabric = InferenceFabric::new();
    // Register local provider
    fabric.register_provider(Box::new(TestReplyProvider {
        name: "llamacpp",
        reply: "local reply",
    }));
    fabric.register_model(test_model(
        "local-gemma",
        "llamacpp",
        50,
        &[ModelCapability::Json, ModelCapability::Local],
        None,
    ));

    // Register cloud provider
    fabric.register_provider(Box::new(TestReplyProvider {
        name: "gemini",
        reply: "cloud reply",
    }));
    fabric.register_model(test_model(
        "gemini-2.5-flash",
        "gemini",
        10,
        &[ModelCapability::Json, ModelCapability::Vision],
        None,
    ));

    // Register account provider (Copilot)
    fabric.register_provider(Box::new(CopilotCliProvider::new(None)));
    fabric.register_model(test_model(
        "auto",
        "copilot",
        50,
        &[ModelCapability::Tools],
        None,
    ));

    // Enable private mode via constructor/setter
    fabric.set_private_mode(true);
    assert_eq!(fabric.default_mode, RoutingMode::Local);
    assert!(fabric.private_mode);

    // In any routing mode, only local models match
    for mode in [
        RoutingMode::Free,
        RoutingMode::Quality,
        RoutingMode::Fast,
        RoutingMode::Hybrid,
        RoutingMode::Local,
    ] {
        let candidates = fabric.select_candidates(mode);
        assert_eq!(candidates.len(), 1, "only 1 candidate in mode {:?}", mode);
        assert_eq!(candidates[0].0.provider, "llamacpp");
    }

    // Requirements-driven select_for also only returns local models
    let req_candidates = fabric.select_for(&RequestRequirements::default());
    assert_eq!(req_candidates.len(), 1);
    assert_eq!(req_candidates[0].0.provider, "llamacpp");

    // Text completion uses local model
    let res = fabric.complete("test prompt").await;
    assert_eq!(res.unwrap(), "local reply");
}

#[tokio::test]
async fn private_mode_fails_plainly_when_no_local_model_available() {
    let mut fabric = InferenceFabric::new().with_private_mode(true);
    // Only cloud providers registered
    fabric.register_provider(Box::new(TestReplyProvider {
        name: "gemini",
        reply: "cloud reply",
    }));
    fabric.register_model(test_model(
        "gemini-flash",
        "gemini",
        10,
        &[ModelCapability::Json, ModelCapability::Vision],
        Some(CapabilityTier::VisionFree),
    ));

    // Text completion should fail with exact message
    let text_res = fabric.complete("test prompt").await;
    assert_eq!(
        text_res.unwrap_err(),
        "Private mode is on and no local model is running (start it: friday private on)"
    );

    // complete_tier (vision) should also fail with exact message and never contact cloud
    let vision_res = fabric
        .complete_tier("gemini", CapabilityTier::VisionFree, "look at this", false)
        .await;
    assert_eq!(
        vision_res.unwrap_err(),
        "Private mode is on and no local model is running (start it: friday private on)"
    );
}

/// LAI-6 exit test, screen half: a pinned vision provider that is a
/// public tier is refused outside an opened gate, never sent the image.
#[tokio::test]
async fn a_pinned_public_tier_is_refused_for_a_screen_ask() {
    let _features = super::guard_on_for_test();
    let mut fabric = InferenceFabric::new();
    fabric.register_provider(Box::new(TestReplyProvider {
        name: "gemini",
        reply: "cloud vision reply",
    }));
    fabric.register_model(test_model(
        "gemini-flash",
        "gemini",
        10,
        &[ModelCapability::Vision],
        Some(CapabilityTier::VisionFree),
    ));
    fabric.public.insert("gemini".to_string());
    let err = fabric
        .complete_tier("gemini", CapabilityTier::VisionFree, "[image]", false)
        .await
        .unwrap_err();
    assert!(err.contains("public free tier"), "{err}");
    fabric.public.clear();
    assert!(fabric
        .complete_tier("gemini", CapabilityTier::VisionFree, "[image]", false)
        .await
        .is_ok());
}

#[tokio::test]
async fn private_mode_vision_complete_tier_uses_local_model_only() {
    let mut fabric = InferenceFabric::new().with_private_mode(true);

    // Cloud vision provider
    fabric.register_provider(Box::new(TestReplyProvider {
        name: "gemini",
        reply: "cloud vision reply",
    }));
    fabric.register_model(test_model(
        "gemini-flash",
        "gemini",
        10,
        &[ModelCapability::Vision],
        Some(CapabilityTier::VisionFree),
    ));

    // Local vision provider
    fabric.register_provider(Box::new(TestReplyProvider {
        name: "llamacpp",
        reply: "local vision reply",
    }));
    fabric.register_model(test_model(
        "gemma3-4b",
        "llamacpp",
        100,
        &[ModelCapability::Local, ModelCapability::Vision],
        Some(CapabilityTier::VisionFree),
    ));

    // complete_tier("gemini") in private mode must redirect to local vision model
    let res = fabric
        .complete_tier("gemini", CapabilityTier::VisionFree, "look at this", false)
        .await;
    assert_eq!(res.unwrap(), "local vision reply");
}
struct RefusingProvider {
    name: &'static str,
    reason: &'static str,
}

#[async_trait]
impl Provider for RefusingProvider {
    fn name(&self) -> &str {
        self.name
    }
    async fn complete(&self, _m: &str, _p: &str, _j: bool) -> Result<String, String> {
        Err(self.reason.to_string())
    }
    async fn check_health(&self) -> bool {
        true
    }
}

#[tokio::test]
async fn when_every_candidate_fails_each_reason_is_reported() {
    let mut fabric = InferenceFabric::new();
    fabric.default_mode = RoutingMode::Free;
    fabric.register_provider(Box::new(RefusingProvider {
        name: "openrouter",
        reason: "429 daily limit reached",
    }));
    fabric.register_provider(Box::new(RefusingProvider {
        name: "opengateway",
        reason: "401 key rejected",
    }));
    let model = |id: &str, provider: &str, latency_ms: u64| ModelInfo {
        id: id.to_string(),
        family: id.to_string(),
        provider: provider.to_string(),
        latency_ms,
        reliability: 1.0,
        capabilities: vec![],
        max_context: 4096,
        tier: None,
    };
    fabric.register_model(model("vend/alpha:free", "openrouter", 5));
    fabric.register_model(model("vend/beta:free", "opengateway", 10));

    let err = fabric.complete("hi").await.expect_err("both refuse");
    // Not just the last one: the person can see which provider is broken and why.
    assert!(err.contains("429 daily limit reached"), "{err}");
    assert!(err.contains("401 key rejected"), "{err}");
    assert!(err.contains("2 tried"), "{err}");
}

#[test]
fn the_failure_list_is_cut_and_capped() {
    let one = |n: usize| ("p".to_string(), format!("m{n}"), "x".repeat(300));
    let text = describe_failures(&(0..6).map(one).collect::<Vec<_>>());
    assert!(text.contains("and 2 more"), "{text}");
    assert!(text.matches("p/m").count() == 4, "{text}");
    assert!(
        text.len() < 700,
        "long errors are cut: {} bytes",
        text.len()
    );
    assert_eq!(describe_failures(&[]), "none could be tried");
}
