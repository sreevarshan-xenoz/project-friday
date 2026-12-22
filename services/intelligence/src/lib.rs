pub mod agent_cli;
pub mod budget;
pub mod compiler;
pub mod context_gate;
pub mod egress;
pub mod first_send;
pub mod live_env;
pub mod parser;
pub mod planner_backend;
pub mod providers;
pub mod qualification;
pub mod router;
pub mod secrets;

pub use compiler::{ModelProvider, PromptAst, PromptCompiler};
pub use context_gate::{
    compose, ContextChannel, ContextComposeError, ContextDecision, ContextGate, ProviderTarget,
};
pub use egress::{
    append_entry, append_entry_bounded, current_egress_context, default_egress_path,
    default_state_dir, flow_entry, log_flow, state_dir_from, with_egress_context, EgressAction,
    EgressContext, EgressEntry, EgressGate, EgressMode, EgressVerdict, FlowLine,
};
pub use parser::{LlmResponse, ParsedTask, ResponseInterpreter};
pub use planner_backend::InferenceBackend;
pub use providers::{
    classify_failure_reason, free_training_choice, free_training_choice_in, http_client,
    http_client_builder, kilo_free_models, kilo_free_models_for, kilo_static_models,
    kilo_static_models_for, open_public_tier_gate, opengateway_models, public_tier_gate,
    public_tiers_from_config, sanitize_candidate_error, set_free_training_choice_in,
    with_ask_reach, with_hedged_answer, CandidateConsideration, CandidateFailure, CapabilityTier,
    CircuitBreaker, CircuitState, CompletionChunk, EmbeddingResult, FreeTrainingChoice,
    HedgeOutcome, InferenceFabric, MockModelClient, ModelCapability, ModelClient, ModelDescriptor,
    ModelInfo, OmniRouteProvider, OmniRouteProviderV2, OpenAiProvider, PersistedProviderHealth,
    Provider, ProviderCapabilities, ProviderMetadata, ProviderV2, ProviderV2Adapter,
    RoutingDecision, RoutingMode, FREE_TRAINING_ASKED_MARKER, FREE_TRAINING_DISCLAIMER,
    FREE_TRAINING_SWITCH, HEDGE_DELAY, HTTP_CONNECT_TIMEOUT, PUBLIC_TIER_PROVIDERS,
};
pub use qualification::{
    routing_score, BenchmarkConfig, Budget, CandidateView, Preference, ProviderHealth,
    QualificationProfile, RequestRequirements, Requirement, QUALIFICATION_SCHEMA_VERSION,
};
pub use router::{CognitiveMode, IntelligenceRouter};
pub use secrets::{
    looks_like_secret, redact_payload, scan_payload, ScopedSecrets, Secret, SecretHit,
    SecretsVault, MIN_SCAN_LENGTH,
};
