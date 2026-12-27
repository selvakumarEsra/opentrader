/*
 * Prometheus metrics of the web server (WEBB-DOC REQ-WEBB-014), served on their own listener
 * (OPENTRADER_METRICS_BIND, off when unset), never on the public port. The names are the contract of the hub's alert
 * rules (market-data-hub deploy/prometheus/rules/opentrader-web.yml):
 *
 *   opentrader_http_responses_total{route, status}  answers by route (a fixed word) and HTTP status code
 *   opentrader_refused_total{reason}                calls refused by a limit; the capacity reasons are clients,
 *                                                   calls_in_flight and history_bars
 *   opentrader_clients                              visitors connected (WebSockets and poll sessions)
 *   opentrader_history_bars                         bars of the history answers under way (REQ-WEBB-005)
 *   opentrader_history_bars_max                     their most (0 = no limit)
 *   opentrader_cache_bytes, opentrader_cache_cap_bytes  the disk cache's size and cap (REQ-WEBB-013)
 *   opentrader_sessions                             signed-in sessions held
 *
 * No label holds a user, an address, a session, a symbol or a token: routes and reasons are fixed words.
 */
use opentrader_core::sync::LockExt;
use std::collections::BTreeMap;
use std::fmt::Write;
use std::sync::Mutex;

/// Why a call was refused (the `reason` label).
pub const REASONS: [&str; 13] = [
    "clients",
    "calls_in_flight",
    "history_bars",
    "rate",
    "body_size",
    "body_timeout",
    "scan_size",
    "subscription",
    "ws_message",
    "no_session",
    "data_source",
    "origin",
    "polls",
];

#[derive(Default)]
pub struct Metrics {
    responses: Mutex<BTreeMap<(&'static str, u16), u64>>,
    refused: Mutex<BTreeMap<&'static str, u64>>,
}

/// The route label of a path: a fixed word, never the path itself (it can hold a symbol).
pub fn route_of(path: &str) -> &'static str {
    match path {
        "/api/health" => "health",
        "/api/events" => "events",
        "/api/poll" => "poll",
        "/auth/callback" | "/hub-auth/callback" => "sign_in",
        p if p.starts_with("/api/invoke/") => "invoke",
        p if p.starts_with("/api/ticker-icon/") => "ticker_icon",
        p if p.starts_with("/hub-auth/") => "sign_in",
        p if p.starts_with("/hub/") => "hub",
        p if p.starts_with("/api/") => "api",
        p if p.starts_with("/assets/") => "assets",
        _ => "page",
    }
}

/// Values read when the metrics are asked for.
pub struct Gauges {
    pub clients: usize,
    pub history_bars: u64,
    pub history_bars_max: u64,
    pub cache_bytes: u64,
    pub cache_cap_bytes: u64,
    pub sessions: usize,
}

impl Metrics {
    pub fn answered(&self, route: &'static str, status: u16) {
        *self.responses.locked().entry((route, status)).or_default() += 1;
    }

    /// A call refused for `reason`, one of [`REASONS`].
    pub fn refused(&self, reason: &'static str) {
        debug_assert!(REASONS.contains(&reason), "{reason}");
        *self.refused.locked().entry(reason).or_default() += 1;
    }

    #[cfg(test)]
    pub fn refused_count(&self, reason: &str) -> u64 {
        self.refused.locked().get(reason).copied().unwrap_or(0)
    }

    /// The Prometheus text format.
    pub fn render(&self, g: &Gauges) -> String {
        let mut out = String::new();
        out.push_str("# HELP opentrader_http_responses_total Answers by route and HTTP status code.\n");
        out.push_str("# TYPE opentrader_http_responses_total counter\n");
        for ((route, status), n) in self.responses.locked().iter() {
            let _ = writeln!(out, "opentrader_http_responses_total{{route=\"{route}\",status=\"{status}\"}} {n}");
        }
        out.push_str("# HELP opentrader_refused_total Calls refused by a limit, by reason.\n");
        out.push_str("# TYPE opentrader_refused_total counter\n");
        let refused = self.refused.locked();
        for reason in REASONS {
            let _ = writeln!(out, "opentrader_refused_total{{reason=\"{reason}\"}} {}", refused.get(reason).copied().unwrap_or(0));
        }
        let gauge = |out: &mut String, name: &str, help: &str, v: u64| {
            let _ = write!(out, "# HELP {name} {help}\n# TYPE {name} gauge\n{name} {v}\n");
        };
        gauge(&mut out, "opentrader_clients", "Visitors connected (WebSockets and poll sessions).", g.clients as u64);
        gauge(&mut out, "opentrader_history_bars", "Bars of the history answers under way.", g.history_bars);
        gauge(&mut out, "opentrader_history_bars_max", "Most bars of the history answers under way (0 = no limit).", g.history_bars_max);
        gauge(&mut out, "opentrader_cache_bytes", "Bytes the bars and archives take on disk.", g.cache_bytes);
        gauge(&mut out, "opentrader_cache_cap_bytes", "Most bytes the bars and archives may take on disk (0 = no limit).", g.cache_cap_bytes);
        gauge(&mut out, "opentrader_sessions", "Signed-in sessions held.", g.sessions as u64);
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn gauges() -> Gauges {
        Gauges { clients: 2, history_bars: 10, history_bars_max: 100, cache_bytes: 5, cache_cap_bytes: 50, sessions: 1 }
    }

    // REQ-WEBB-014.A2, A3
    #[test]
    fn renders_the_text_format_without_identifying_labels() {
        let m = Metrics::default();
        m.answered(route_of("/api/invoke/get_daily_history"), 200);
        m.answered(route_of("/api/ticker-icon/aHR0cHM6Ly9leGFtcGxlLmNvbS9BQVBMLnBuZw"), 502);
        m.answered(route_of("/hub/market/v1/bars/NSE:RELIANCE"), 200);
        m.refused("body_size");
        let text = m.render(&gauges());
        assert!(text.contains("opentrader_http_responses_total{route=\"invoke\",status=\"200\"} 1"), "{text}");
        assert!(text.contains("opentrader_http_responses_total{route=\"ticker_icon\",status=\"502\"} 1"));
        assert!(text.contains("opentrader_refused_total{reason=\"body_size\"} 1"));
        assert!(text.contains("opentrader_refused_total{reason=\"clients\"} 0"));
        assert!(text.contains("opentrader_cache_bytes 5\n") && text.contains("opentrader_cache_cap_bytes 50\n"));
        // Every label value is one of the fixed words.
        for line in text.lines().filter(|l| !l.starts_with('#')) {
            assert!(!line.contains("RELIANCE") && !line.contains("AAPL") && !line.contains("127.0.0.1"), "{line}");
            if let Some(labels) = line.split_once('{').map(|(_, r)| r.split_once('}').unwrap().0) {
                for kv in labels.split(',') {
                    let (k, v) = kv.split_once('=').unwrap();
                    let v = v.trim_matches('"');
                    match k {
                        "route" => assert!(["invoke", "ticker_icon", "hub", "health", "events", "poll", "sign_in", "api", "assets", "page"].contains(&v)),
                        "status" => assert!(v.parse::<u16>().is_ok()),
                        "reason" => assert!(REASONS.contains(&v)),
                        other => panic!("unexpected label {other}"),
                    }
                }
            }
        }
    }
}
