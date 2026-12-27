//! Writes a made-up `CLAUDE_HOME` for demos, screenshots and the website's
//! terminal recording.
//!
//! Anything recorded against a real `~/.claude` publishes project names, file
//! paths and prompts, and a published GIF cannot be taken back. The test
//! fixture in `tests/cli.rs` is safe but too small to show what a search across
//! many sessions looks like, so this builds a larger corpus out of invented
//! projects instead. Every name, path and line below is fiction.
//!
//! Timestamps are relative to today, so `-s 7d` and `cs activity -s 30d` have
//! something to show whenever the recording is regenerated.
//!
//! ```sh
//! cargo run --example demo_corpus -- /tmp/cs-demo
//! CLAUDE_HOME=/tmp/cs-demo cs 'rate limit'
//! ```

use jiff::tz::TimeZone;
use jiff::{Span, Timestamp, ZonedDateTime};
use serde_json::{json, Value};
use std::path::Path;

/// One invented session: where it ran, when, and what was said.
struct Session {
    project: &'static str,
    days_ago: i64,
    hour: u32,
    branch: &'static str,
    title: &'static str,
    turns: &'static [(&'static str, &'static str)],
    /// Tool calls the assistant made after its first answer: (tool, path or command).
    tools: &'static [(&'static str, &'static str)],
}

const SESSIONS: &[Session] = &[
    Session {
        project: "storefront",
        days_ago: 27,
        hour: 9,
        branch: "main",
        title: "Stripe webhook signature failures",
        turns: &[
            ("user", "the stripe webhook keeps failing signature verification in staging"),
            ("assistant", "The handler parses the body as JSON before verifying it. Stripe signs the raw bytes, so the stripe webhook must read the raw request body first and only then decode it."),
            ("user", "fixed, thanks. can we add a test that replays a signed payload?"),
            ("assistant", "Added a test that signs a fixture payload with the test secret and posts it to the webhook route."),
        ],
        tools: &[
            ("Read", "/home/dev/storefront/app/payments/webhooks.py"),
            ("Edit", "/home/dev/storefront/app/payments/webhooks.py"),
            ("Write", "/home/dev/storefront/tests/test_webhooks.py"),
            ("Bash", "pytest tests/test_webhooks.py"),
        ],
    },
    Session {
        project: "storefront",
        days_ago: 21,
        hour: 14,
        branch: "checkout-retry",
        title: "Retry failed checkout calls",
        turns: &[
            ("user", "payment provider returns 429 under load. add a rate limit aware retry to checkout"),
            ("assistant", "I'll wrap the client call in an exponential backoff that honours the Retry-After header, capped at three attempts so a rate limit never stalls checkout for long."),
            ("user", "should idempotency keys be reused across retries?"),
            ("assistant", "Yes. Reuse the same idempotency key for every retry of one checkout, otherwise a retry after a timeout can charge twice."),
        ],
        tools: &[
            ("Edit", "/home/dev/storefront/app/payments/client.py"),
            ("Edit", "/home/dev/storefront/app/checkout/views.py"),
            ("Bash", "pytest -k checkout"),
        ],
    },
    Session {
        project: "weather-api",
        days_ago: 18,
        hour: 10,
        branch: "main",
        title: "Rate limit the public forecast endpoint",
        turns: &[
            ("user", "we need a rate limit on /forecast, 60 requests per minute per api key"),
            ("assistant", "A token bucket per API key in Redis fits: one key per bucket, refilled lazily on each request, so there is no background job to run."),
            ("user", "what should the response be when the limit is hit?"),
            ("assistant", "429 with a Retry-After header and the remaining quota in X-RateLimit-Remaining, so clients can back off without guessing."),
        ],
        tools: &[
            ("Write", "/home/dev/weather-api/src/middleware/ratelimit.ts"),
            ("Edit", "/home/dev/weather-api/src/server.ts"),
            ("Bash", "npm test -- ratelimit"),
        ],
    },
    Session {
        project: "weather-api",
        days_ago: 12,
        hour: 16,
        branch: "cache-forecasts",
        title: "Cache forecasts by grid cell",
        turns: &[
            ("user", "forecast latency is bad, can we cache upstream responses?"),
            ("assistant", "Cache by grid cell rather than by exact coordinates: nearby requests then share an entry, and a 10 minute TTL matches how often the upstream model updates."),
            ("user", "does the cache change how the rate limit counts?"),
            ("assistant", "No. The rate limit middleware runs before the cache lookup, so a cached response still counts against the key."),
        ],
        tools: &[
            ("Write", "/home/dev/weather-api/src/cache/grid.ts"),
            ("Edit", "/home/dev/weather-api/src/routes/forecast.ts"),
        ],
    },
    Session {
        project: "dotfiles",
        days_ago: 15,
        hour: 21,
        branch: "main",
        title: "Faster shell startup",
        turns: &[
            ("user", "my zsh takes two seconds to start, find out why"),
            ("assistant", "Profiling with zprof shows nvm's init script takes most of it. Loading nvm lazily, on the first call to node, brings startup under 100ms."),
        ],
        tools: &[("Bash", "zsh -i -c exit"), ("Edit", "/home/dev/dotfiles/zsh/.zshrc")],
    },
    Session {
        project: "storefront",
        days_ago: 9,
        hour: 11,
        branch: "orders-index",
        title: "Slow orders query",
        turns: &[
            ("user", "the admin orders page times out, the query filters on customer and status"),
            ("assistant", "EXPLAIN shows a sequential scan. A composite index on (customer_id, status, created_at) covers the filter and the sort."),
            ("user", "the orders table is large, will the migration lock it?"),
            ("assistant", "Build it with CREATE INDEX CONCURRENTLY in a migration that runs outside a transaction; writes keep flowing while it builds."),
        ],
        tools: &[
            ("Write", "/home/dev/storefront/migrations/0042_orders_customer_status.py"),
            ("Bash", "python manage.py sqlmigrate orders 0042"),
        ],
    },
    Session {
        project: "field-notes",
        days_ago: 7,
        hour: 19,
        branch: "main",
        title: "Static blog with dark mode",
        turns: &[
            ("user", "add a dark mode toggle to the blog that remembers the choice"),
            ("assistant", "The toggle sets a data-theme attribute and stores it in localStorage; a small inline script applies it before first paint so the page never flashes light."),
        ],
        tools: &[
            ("Edit", "/home/dev/field-notes/layouts/base.html"),
            ("Write", "/home/dev/field-notes/static/theme.js"),
        ],
    },
    Session {
        project: "weather-api",
        days_ago: 5,
        hour: 9,
        branch: "main",
        title: "Rate limit bypass for internal clients",
        turns: &[
            ("user", "the dashboard hits the rate limit during its morning refresh"),
            ("assistant", "Rather than exempting it by IP, give internal clients their own API key class with a higher bucket size. The rate limit stays in one place and the exemption is auditable."),
        ],
        tools: &[
            ("Edit", "/home/dev/weather-api/src/middleware/ratelimit.ts"),
            ("Edit", "/home/dev/weather-api/src/auth/keys.ts"),
        ],
    },
    Session {
        project: "storefront",
        days_ago: 3,
        hour: 15,
        branch: "flaky-tests",
        title: "Flaky checkout test",
        turns: &[
            ("user", "test_checkout_retry is flaky in CI"),
            ("assistant", "It sleeps for real between retries and races the timeout. Injecting a fake clock into the backoff makes it deterministic and takes the test from four seconds to a few milliseconds."),
        ],
        tools: &[
            ("Edit", "/home/dev/storefront/app/payments/client.py"),
            ("Edit", "/home/dev/storefront/tests/test_checkout.py"),
            ("Bash", "pytest tests/test_checkout.py --count 50"),
        ],
    },
    Session {
        project: "field-notes",
        days_ago: 1,
        hour: 20,
        branch: "main",
        title: "RSS feed for the blog",
        turns: &[
            ("user", "generate an rss feed with the ten newest posts"),
            ("assistant", "Added a feed template that renders the ten newest posts with full content and absolute links, and linked it from the page head so readers discover it."),
        ],
        tools: &[("Write", "/home/dev/field-notes/layouts/rss.xml")],
    },
    Session {
        project: "weather-api",
        days_ago: 0,
        hour: 10,
        branch: "metrics",
        title: "Expose rate limit metrics",
        turns: &[
            ("user", "how often are clients actually hitting the rate limit?"),
            ("assistant", "Nothing records it yet. I've added a counter labelled by key class, incremented whenever the middleware returns 429, and exposed it on /metrics."),
        ],
        tools: &[
            ("Edit", "/home/dev/weather-api/src/middleware/ratelimit.ts"),
            ("Write", "/home/dev/weather-api/src/metrics.ts"),
        ],
    },
];

fn main() {
    let Some(out) = std::env::args().nth(1) else {
        eprintln!("usage: cargo run --example demo_corpus -- <dir>");
        std::process::exit(2);
    };
    let root = Path::new(&out);
    if root.join("projects").exists() {
        // Refuse rather than overwrite: pointed at a real home by mistake, this
        // would otherwise write fiction into someone's history.
        eprintln!("{} already has a projects/ directory; pick an empty one", root.display());
        std::process::exit(2);
    }
    let mut history = String::new();
    for (i, s) in SESSIONS.iter().enumerate() {
        let sid = format!(
            "{:08x}-{:04x}-4{:03x}-8{:03x}-{:012x}",
            0x3f2a_1b9c + i * 0x0101_0101,
            i,
            i,
            i,
            i
        );
        let cwd = format!("/home/dev/{}", s.project);
        let day = ZonedDateTime::now().date().checked_sub(Span::new().days(s.days_ago)).unwrap();
        let start: Timestamp = day
            .at(s.hour as i8, 0, 0, 0)
            .to_zoned_datetime(TimeZone::system())
            .unwrap()
            .timestamp();
        let at = |minute: i64| start.checked_add(Span::new().minutes(minute)).unwrap();
        let mut minute = 0;
        // Whole minutes, so the milliseconds the transcripts carry are always zero.
        let mut ts = || {
            minute += 2;
            at(minute).strftime("%Y-%m-%dT%H:%M:%S.000Z").to_string()
        };
        let mut records = Vec::new();
        let mut parent = String::new();
        for (n, (role, text)) in s.turns.iter().enumerate() {
            let uuid = format!("{sid}-{n}");
            let content =
                if *role == "user" { json!(text) } else { json!([{"type": "text", "text": text}]) };
            let mut r = json!({
                "type": role, "sessionId": sid, "cwd": cwd, "gitBranch": s.branch,
                "timestamp": ts(), "isSidechain": false, "uuid": uuid, "parentUuid": parent,
                "message": {"role": role, "content": content},
            });
            if *role == "assistant" {
                with_usage(&mut r, i, n);
            } else {
                let ms =
                    r["timestamp"].as_str().unwrap().parse::<Timestamp>().unwrap().as_millisecond();
                history.push_str(&line(&json!({
                    "display": text, "project": cwd, "timestamp": ms, "sessionId": sid,
                })));
            }
            records.push(r);
            parent = uuid;
            if n == 1 && !s.tools.is_empty() {
                let blocks: Vec<Value> = s
                    .tools
                    .iter()
                    .map(|(tool, arg)| {
                        let input = if *tool == "Bash" {
                            json!({"command": arg})
                        } else {
                            json!({"file_path": arg})
                        };
                        json!({"type": "tool_use", "name": tool, "input": input})
                    })
                    .collect();
                let mut r = json!({
                    "type": "assistant", "sessionId": sid, "cwd": cwd, "gitBranch": s.branch,
                    "timestamp": ts(), "isSidechain": false,
                    "message": {"role": "assistant", "content": blocks},
                });
                with_usage(&mut r, i, n + 1);
                records.push(r);
            }
        }
        records.push(json!({"type": "ai-title", "aiTitle": s.title, "sessionId": sid}));
        let dir = root.join("projects").join(cwd.replace('/', "-"));
        std::fs::create_dir_all(&dir).unwrap();
        let body: String = records.iter().map(line).collect();
        let path = dir.join(format!("{sid}.jsonl"));
        std::fs::write(&path, body).unwrap();
        // `cs sessions` orders by modification time, which would otherwise be
        // the moment this ran for every session alike.
        let last = std::time::SystemTime::try_from(at(minute)).unwrap();
        std::fs::File::options()
            .write(true)
            .open(&path)
            .and_then(|f| f.set_modified(last))
            .unwrap();
    }
    std::fs::write(root.join("history.jsonl"), history).unwrap();
    println!("wrote {} sessions to {}", SESSIONS.len(), root.display());
}

/// Every assistant reply carries a model and a usage block, as real ones do,
/// so `cs stats` has no "unknown" row to explain.
fn with_usage(r: &mut Value, session: usize, turn: usize) {
    r["message"]["model"] =
        json!(if session.is_multiple_of(3) { "claude-sonnet-5" } else { "claude-opus-5" });
    r["message"]["usage"] = json!({
        "input_tokens": 1200 + 37 * turn, "output_tokens": 300 + 11 * turn,
        "cache_read_input_tokens": 9000 + 450 * turn, "cache_creation_input_tokens": 800,
    });
}

fn line(v: &Value) -> String {
    format!("{}\n", serde_json::to_string(v).unwrap())
}
