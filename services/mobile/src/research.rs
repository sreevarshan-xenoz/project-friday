//! `friday research <topic>`: what people have been saying about a topic
//! lately, from sources that need no key or login: Hacker News and GitHub. (Reddit
//! turns away requests without a login, so it isn't used.) Each source's top items are ranked by its own score (points,
//! upvotes, stars) and listed with their links. Nothing goes to a model; a
//! typed command only, never in private mode, each request logged in
//! `egress.jsonl` like a web search, secrets in the topic masked first.

use std::time::Duration;

use serde_json::Value;

const SHOWN: usize = 5;

#[derive(Debug, Clone, PartialEq)]
pub struct Item {
    pub title: String,
    pub url: String,
    pub score: u64,
    pub comments: u64,
}

fn text(v: &Value, key: &str) -> String {
    v[key].as_str().unwrap_or_default().trim().to_string()
}

pub fn parse_hn(body: &str) -> Vec<Item> {
    let v: Value = serde_json::from_str(body).unwrap_or_default();
    v["hits"]
        .as_array()
        .into_iter()
        .flatten()
        .filter(|h| !text(h, "title").is_empty() && !text(h, "objectID").is_empty())
        .map(|h| Item {
            title: text(h, "title"),
            url: format!(
                "https://news.ycombinator.com/item?id={}",
                text(h, "objectID")
            ),
            score: h["points"].as_u64().unwrap_or(0),
            comments: h["num_comments"].as_u64().unwrap_or(0),
        })
        .collect()
}

pub fn parse_github(body: &str) -> Vec<Item> {
    let v: Value = serde_json::from_str(body).unwrap_or_default();
    v["items"]
        .as_array()
        .into_iter()
        .flatten()
        .filter(|r| !text(r, "full_name").is_empty() && text(r, "html_url").starts_with("https://"))
        .map(|r| {
            let about = text(r, "description");
            Item {
                title: if about.is_empty() {
                    text(r, "full_name")
                } else {
                    let short: String = about.chars().take(90).collect();
                    format!("{}: {short}", text(r, "full_name"))
                },
                url: text(r, "html_url"),
                score: r["stargazers_count"].as_u64().unwrap_or(0),
                comments: 0,
            }
        })
        .collect()
}

/// One source's block: the top few by score, or why there are none.
fn block(name: &str, unit: &str, got: &Result<Vec<Item>, String>) -> String {
    let mut out = format!("{name}\n");
    match got {
        Err(e) => out.push_str(&format!("  couldn't be reached ({e})\n")),
        Ok(items) if items.is_empty() => out.push_str("  nothing in this time\n"),
        Ok(items) => {
            let mut top: Vec<&Item> = items.iter().collect();
            top.sort_by_key(|a| std::cmp::Reverse(a.score));
            for i in top.into_iter().take(SHOWN) {
                let talk = if i.comments > 0 {
                    format!(", {} comments", i.comments)
                } else {
                    String::new()
                };
                out.push_str(&format!(
                    "  {} {unit}{talk}: {}\n    {}\n",
                    i.score, i.title, i.url
                ));
            }
        }
    }
    out
}

pub fn report(
    topic: &str,
    days: u32,
    hn: &Result<Vec<Item>, String>,
    github: &Result<Vec<Item>, String>,
) -> String {
    format!(
        "What people have said about \"{topic}\" in the last {days} days, each source by its own score:\n\n{}\n{}",
        block("Hacker News", "points", hn),
        block("GitHub (repositories pushed to in this time)", "stars", github),
    )
}

async fn get(
    client: &reqwest::Client,
    url: &str,
    provider: &str,
    topic_chars: usize,
) -> Result<String, String> {
    let sent = client
        .get(url)
        .header(
            "User-Agent",
            format!(
                "FRIDAY/{} (desktop assistant; https://github.com/sreevarshan-xenoz/project-friday)",
                env!("CARGO_PKG_VERSION")
            ),
        )
        .send()
        .await;
    let got = match sent {
        Err(e) => Err(if e.is_timeout() {
            "timed out".to_string()
        } else {
            "no connection".to_string()
        }),
        Ok(r) if !r.status().is_success() => Err(format!("HTTP {}", r.status().as_u16())),
        Ok(r) => r.text().await.map_err(|_| "unreadable answer".to_string()),
    };
    let ctx = friday_intelligence::current_egress_context();
    friday_intelligence::append_entry(
        &friday_intelligence::default_egress_path(),
        &friday_intelligence::EgressEntry {
            ts: chrono::Utc::now().to_rfc3339(),
            goal_id: ctx.goal_id,
            provider: provider.to_string(),
            model: "-".to_string(),
            kinds: vec!["search".to_string()],
            text_chars: topic_chars,
            outcome: if got.is_ok() { "ok" } else { "error" }.to_string(),
            ..Default::default()
        },
    );
    got
}

/// The report for `topic` over the last `days` days. Secrets in the topic are
/// masked before anything is sent.
pub async fn run(topic: &str, days: u32, now: i64) -> String {
    let (topic, _) = friday_goal_execution::mask_secrets(topic);
    let topic = topic.trim().to_string();
    if topic.is_empty() {
        return "Usage: friday research <topic> [--days N]".to_string();
    }
    let since = now - i64::from(days) * 86_400;
    let q = crate::web_search::urlencode(&topic);
    let client = reqwest::Client::builder()
        .timeout(Duration::from_secs(8))
        .build()
        .unwrap_or_default();
    let n = topic.chars().count();
    let day = chrono::DateTime::from_timestamp(since, 0)
        .unwrap_or_default()
        .format("%Y-%m-%d");
    let hn_url = format!("https://hn.algolia.com/api/v1/search?query={q}&tags=story&numericFilters=created_at_i%3E{since}&hitsPerPage=20");
    let github_url = format!("https://api.github.com/search/repositories?q={q}+pushed%3A%3E%3D{day}&sort=stars&per_page=10");
    let (hn, github) = tokio::join!(
        get(&client, &hn_url, "hackernews", n),
        get(&client, &github_url, "github", n),
    );
    report(
        &topic,
        days,
        &hn.map(|b| parse_hn(&b)),
        &github.map(|b| parse_github(&b)),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hacker_news_hits_become_ranked_items_with_discussion_links() {
        let body = r#"{"hits":[
            {"title":"Show HN: a thing","objectID":"101","points":412,"num_comments":98},
            {"title":"","objectID":"102","points":5},
            {"title":"Small one","objectID":"103","points":3,"num_comments":null}]}"#;
        let items = parse_hn(body);
        assert_eq!(items.len(), 2);
        assert_eq!(items[0].url, "https://news.ycombinator.com/item?id=101");
        assert_eq!((items[0].score, items[0].comments), (412, 98));
        assert_eq!(items[1].comments, 0);
        assert!(parse_hn("not json").is_empty());
    }

    #[test]
    fn github_repositories_carry_stars_and_a_cut_description() {
        let long = "d".repeat(200);
        let body = format!(
            r#"{{"items":[{{"full_name":"a/b","description":"{long}","html_url":"https://github.com/a/b","stargazers_count":1200}},
            {{"full_name":"c/d","description":null,"html_url":"javascript:alert(1)","stargazers_count":9}}]}}"#
        );
        let items = parse_github(&body);
        assert_eq!(items.len(), 1);
        assert_eq!(items[0].score, 1200);
        assert_eq!(items[0].title.chars().count(), "a/b: ".len() + 90);
    }

    #[test]
    fn the_report_ranks_each_source_and_says_what_failed() {
        let it = |t: &str, s: u64| Item {
            title: t.into(),
            url: format!("https://example.com/{t}"),
            score: s,
            comments: 0,
        };
        let many: Vec<Item> = (1..=8).map(|n| it(&format!("t{n}"), n)).collect();
        let r = report("rust", 30, &Ok(many), &Err("HTTP 429".into()));
        assert!(r.contains("\"rust\" in the last 30 days"));
        // Highest first, five shown.
        let first = r.find("8 points: t8").unwrap();
        assert!(first < r.find("7 points: t7").unwrap());
        assert!(r.contains("4 points: t4") && !r.contains("3 points: t3"));
        assert!(r.contains("couldn't be reached (HTTP 429)"));
        let none = report("x", 7, &Ok(vec![]), &Ok(vec![]));
        assert!(none.contains("nothing in this time"));
    }
}
