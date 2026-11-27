/*
 * The Stock panel's Analysis tab (specs/stock-panel.md REQ-STOCK-007): a US stock's daily short volume and its short
 * interest, from FINRA's public data (no account needed).
 *
 * Daily short volume: FINRA's Reg SHO files of each trading day, one per trade reporting facility
 * (cdn.finra.org/equity/regsho/daily/<facility>shvol<YYYYMMDD>.txt; FNSQ and FNQC are Nasdaq's, FNYX NYSE's), lines
 * `Date|Symbol|ShortVolume|ShortExemptVolume|TotalVolume|Market`. A day's three files are read once and kept on disk
 * as one small file of every symbol's numbers; a day FINRA has no file for (a holiday) is kept as empty once it is
 * past, so it is not asked again.
 *
 * Short interest: FINRA's consolidated short interest, reported twice a month (api.finra.org, the
 * consolidatedShortInterest dataset), the last two years, kept in memory for six hours.
 */
use chrono::{Datelike, Duration as Days, NaiveDate, Weekday};
use opentrader_core::net::SharedClient;
use opentrader_core::sync::LockExt;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::{Duration, Instant};
use tauri::{AppHandle, Manager};

static CLIENT: SharedClient = SharedClient::new(|b| b.connect_timeout(Duration::from_secs(15)).timeout(Duration::from_secs(60)));

const DAILY_URL: &str = "https://cdn.finra.org/equity/regsho/daily";
/// The facilities whose files make a day: Nasdaq (Carteret, Chicago) and NYSE.
const FACILITIES: [(&str, Venue); 3] = [("FNSQ", Venue::Nasdaq), ("FNQC", Venue::Nasdaq), ("FNYX", Venue::Nyse)];
const INTEREST_URL: &str = "https://api.finra.org/data/group/otcMarket/name/consolidatedShortInterest";
/// Trading days of short volume shown.
pub const DAYS: usize = 30;
/// Days of files kept on disk.
const KEEP_DAYS: i64 = 60;
const INTEREST_FRESH: Duration = Duration::from_secs(6 * 3600);
const VOLUME_FRESH: Duration = Duration::from_secs(1800);
/// Exchanges of US stocks (or none: a bare ticker).
const US: &[&str] = &["", "US", "NASDAQ", "NYSE", "AMEX", "ARCA", "NYSEARCA", "BATS", "CBOE", "OTC", "IEX"];
pub const US_ONLY: &str = "US_ONLY";

#[derive(Clone, Copy)]
enum Venue {
    Nasdaq,
    Nyse,
}

/// One symbol's numbers of a day: Nasdaq short and total, NYSE short and total.
type Row = [f64; 4];

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct ShortVolumeDay {
    /// YYYY-MM-DD.
    pub date: String,
    pub short: f64,
    pub total: f64,
    pub nasdaq_short: f64,
    pub nyse_short: f64,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct ShortVolume {
    /// Oldest first.
    pub days: Vec<ShortVolumeDay>,
    /// Days whose files could not be read now (FINRA unreachable): the newest missing, or null.
    pub unread: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct ShortInterest {
    /// The settlement date, YYYY-MM-DD.
    pub date: String,
    pub short_interest: f64,
    pub avg_daily_volume: Option<f64>,
    pub days_to_cover: Option<f64>,
    pub change_percent: Option<f64>,
}

#[derive(Default)]
pub struct ShortData {
    volume: Mutex<HashMap<String, (Instant, ShortVolume)>>,
    interest: Mutex<HashMap<String, (Instant, Vec<ShortInterest>)>>,
    /// One reader of the day files at a time (two panels don't download a day twice).
    reading: tokio::sync::Mutex<()>,
}

/// The FINRA ticker of a US symbol, or None for another market's.
pub fn us_ticker(symbol: &str) -> Option<String> {
    let s = symbol.trim().to_ascii_uppercase();
    let (ex, t) = s.split_once(':').unwrap_or(("", &s));
    (US.contains(&ex) && !t.is_empty() && t.len() <= 12).then(|| t.replace(['/', '-'], "."))
}

/// The trading days (weekdays) before `today`, newest first, `n` of them plus `extra` for holidays.
pub fn weekdays_before(today: NaiveDate, n: usize) -> Vec<NaiveDate> {
    let mut out = Vec::with_capacity(n);
    let mut d = today;
    while out.len() < n {
        d -= Days::days(1);
        if !matches!(d.weekday(), Weekday::Sat | Weekday::Sun) {
            out.push(d);
        }
    }
    out
}

/// A facility file's rows: symbol → (short, total).
pub fn parse_file(text: &str) -> HashMap<String, (f64, f64)> {
    text.lines()
        .skip(1)
        .filter_map(|l| {
            let f: Vec<&str> = l.split('|').collect();
            if f.len() < 5 {
                return None;
            }
            let short: f64 = f[2].trim().parse().ok()?;
            let total: f64 = f[4].trim().parse().ok()?;
            Some((f[1].trim().to_string(), (short, total)))
        })
        .collect()
}

fn dir(app: &AppHandle) -> Option<PathBuf> {
    Some(app.path().app_cache_dir().ok()?.join("finra-short-volume"))
}

fn file_of(dir: &Path, d: NaiveDate) -> PathBuf {
    dir.join(format!("{}.json", d.format("%Y%m%d")))
}

/// A day read before, from disk.
fn kept(dir: &Path, d: NaiveDate) -> Option<HashMap<String, Row>> {
    let text = std::fs::read(file_of(dir, d)).ok()?;
    serde_json::from_slice(&text).ok()
}

enum Fetched {
    Day(HashMap<String, Row>),
    /// FINRA has no file of that day.
    None,
}

async fn fetch_day(d: NaiveDate) -> Result<Fetched, String> {
    let client = CLIENT.get();
    let mut rows: HashMap<String, Row> = HashMap::new();
    for (facility, venue) in FACILITIES {
        let url = format!("{DAILY_URL}/{facility}shvol{}.txt", d.format("%Y%m%d"));
        let r = client.get(&url).send().await.map_err(|e| e.to_string())?;
        if r.status() == reqwest::StatusCode::NOT_FOUND || r.status() == reqwest::StatusCode::FORBIDDEN {
            return Ok(Fetched::None);
        }
        if !r.status().is_success() {
            return Err(format!("FINRA answered {}", r.status()));
        }
        let text = r.text().await.map_err(|e| e.to_string())?;
        for (sym, (short, total)) in parse_file(&text) {
            let row = rows.entry(sym).or_insert([0.0; 4]);
            let at = match venue {
                Venue::Nasdaq => 0,
                Venue::Nyse => 2,
            };
            row[at] += short;
            row[at + 1] += total;
        }
    }
    Ok(Fetched::Day(rows))
}

/// The day's numbers of `ticker` from a day's rows.
pub fn day_of(date: NaiveDate, rows: &HashMap<String, Row>, ticker: &str) -> Option<ShortVolumeDay> {
    let r = rows.get(ticker)?;
    let total = r[1] + r[3];
    (total > 0.0).then(|| ShortVolumeDay { date: date.format("%Y-%m-%d").to_string(), short: r[0] + r[2], total, nasdaq_short: r[0], nyse_short: r[2] })
}

/// "Today" in New York (close enough: FINRA posts a day's files in its evening).
fn today_et() -> NaiveDate {
    (opentrader_core::clock::utc() - Days::hours(5)).date_naive()
}

async fn read_volume(app: &AppHandle, ticker: &str) -> ShortVolume {
    let st = &app.state::<ShortData>();
    let _one = st.reading.lock().await;
    let Some(dir) = dir(app) else { return ShortVolume::default() };
    let _ = std::fs::create_dir_all(&dir);
    let today = today_et();
    // Enough weekdays for 30 trading days with a few holidays.
    let dates = weekdays_before(today + Days::days(1), DAYS + 4);
    let mut days = Vec::new();
    let mut unread = None;
    for d in dates.iter().copied() {
        let rows = match kept(&dir, d) {
            Some(r) => Some(r),
            None => match fetch_day(d).await {
                Ok(Fetched::Day(r)) => {
                    let _ = opentrader_core::files::write_atomic(&file_of(&dir, d), &serde_json::to_vec(&r).unwrap_or_default());
                    Some(r)
                }
                Ok(Fetched::None) => {
                    // A past day without files (a holiday) is kept as such; today's may still come.
                    if d < today - Days::days(1) {
                        let _ = opentrader_core::files::write_atomic(&file_of(&dir, d), b"{}");
                    }
                    None
                }
                Err(e) => {
                    eprintln!("[short volume] {d}: {e}");
                    unread.get_or_insert_with(|| d.format("%Y-%m-%d").to_string());
                    None
                }
            },
        };
        if let Some(day) = rows.as_ref().and_then(|r| day_of(d, r, ticker)) {
            days.push(day);
        }
        if days.len() >= DAYS {
            break;
        }
    }
    prune(&dir, today);
    days.reverse();
    ShortVolume { days, unread }
}

/// Files older than KEEP_DAYS go.
fn prune(dir: &Path, today: NaiveDate) {
    let oldest = today - Days::days(KEEP_DAYS);
    let Ok(list) = std::fs::read_dir(dir) else { return };
    for e in list.flatten() {
        let name = e.file_name().to_string_lossy().to_string();
        if let Some(d) = name.strip_suffix(".json").and_then(|s| NaiveDate::parse_from_str(s, "%Y%m%d").ok()) {
            if d < oldest {
                let _ = std::fs::remove_file(e.path());
            }
        }
    }
}

/// A US stock's daily short volume, the last 30 trading days FINRA has, oldest first.
#[tauri::command]
#[specta::specta]
pub async fn short_volume(app: AppHandle, symbol: String) -> Result<ShortVolume, String> {
    let ticker = us_ticker(&symbol).ok_or_else(|| US_ONLY.to_string())?;
    if let Some((at, v)) = app.state::<ShortData>().volume.locked().get(&ticker) {
        if at.elapsed() < VOLUME_FRESH && v.unread.is_none() {
            return Ok(v.clone());
        }
    }
    let v = read_volume(&app, &ticker).await;
    app.state::<ShortData>().volume.locked().insert(ticker, (Instant::now(), v.clone()));
    Ok(v)
}

/// The reports of FINRA's short interest dataset.
pub fn parse_interest(v: &Value) -> Vec<ShortInterest> {
    let n = |r: &Value, k: &str| r.get(k).and_then(Value::as_f64).filter(|x| x.is_finite());
    let mut out: Vec<ShortInterest> = v
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|r| {
            Some(ShortInterest {
                date: r.get("settlementDate")?.as_str()?.to_string(),
                short_interest: n(r, "currentShortPositionQuantity")?,
                avg_daily_volume: n(r, "averageDailyVolumeQuantity"),
                days_to_cover: n(r, "daysToCoverQuantity"),
                change_percent: n(r, "changePercent"),
            })
        })
        .collect();
    out.sort_by(|a, b| a.date.cmp(&b.date));
    out.dedup_by(|a, b| a.date == b.date);
    out
}

/// A US stock's short interest reports of the last two years, oldest first.
#[tauri::command]
#[specta::specta]
pub async fn short_interest(app: AppHandle, symbol: String) -> Result<Vec<ShortInterest>, String> {
    let ticker = us_ticker(&symbol).ok_or_else(|| US_ONLY.to_string())?;
    if let Some((at, v)) = app.state::<ShortData>().interest.locked().get(&ticker) {
        if at.elapsed() < INTEREST_FRESH {
            return Ok(v.clone());
        }
    }
    let today = today_et();
    let body = json!({
        "compareFilters": [{ "fieldName": "symbolCode", "fieldValue": ticker, "compareType": "EQUAL" }],
        "dateRangeFilters": [{ "fieldName": "settlementDate", "startDate": (today - Days::days(731)).format("%Y-%m-%d").to_string(), "endDate": today.format("%Y-%m-%d").to_string() }],
        "limit": 200,
    });
    let r = CLIENT.get().post(INTEREST_URL).header("Accept", "application/json").json(&body).send().await.map_err(|e| format!("FINRA could not be reached: {e}"))?;
    if !r.status().is_success() {
        return Err(format!("FINRA answered {}", r.status()));
    }
    // No report: an empty body.
    let text = r.text().await.map_err(|e| e.to_string())?;
    let v: Value = if text.trim().is_empty() { Value::Array(vec![]) } else { serde_json::from_str(&text).map_err(|e| e.to_string())? };
    let list = parse_interest(&v);
    app.state::<ShortData>().interest.locked().insert(ticker, (Instant::now(), list.clone()));
    Ok(list)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn us_symbols_only() {
        assert_eq!(us_ticker("US:NVDA").as_deref(), Some("NVDA"));
        assert_eq!(us_ticker("NASDAQ:aapl").as_deref(), Some("AAPL"));
        assert_eq!(us_ticker("NYSE:BRK/B").as_deref(), Some("BRK.B"));
        assert_eq!(us_ticker("HK:00700"), None);
        assert_eq!(us_ticker("NSE:RELIANCE"), None);
    }

    // specs/stock-panel.md REQ-STOCK-007.A1
    #[test]
    fn a_day_sums_the_facilities() {
        let q = parse_file("Date|Symbol|ShortVolume|ShortExemptVolume|TotalVolume|Market\n20261202|NVDA|39158247.872756|284810|92531380.312195|Q\n20261202|X|1|0|2|Q\nbad line\n");
        assert_eq!(q["NVDA"], (39158247.872756, 92531380.312195));
        let mut rows: HashMap<String, Row> = HashMap::new();
        rows.insert("NVDA".into(), [39158247.87 + 1026269.85, 92531380.31 + 2678375.94, 1335433.0, 4356370.47]);
        let d = day_of(NaiveDate::from_ymd_opt(2026, 12, 2).unwrap(), &rows, "NVDA").unwrap();
        assert_eq!(d.date, "2026-12-02");
        assert!((d.short / d.total * 100.0 - 41.70).abs() < 0.01);
        assert_eq!(d.nyse_short, 1335433.0);
        assert!(day_of(NaiveDate::from_ymd_opt(2026, 12, 2).unwrap(), &rows, "AAPL").is_none());
    }

    #[test]
    fn weekdays_skip_weekends() {
        let d = weekdays_before(NaiveDate::from_ymd_opt(2026, 12, 7).unwrap(), 3); // a Monday
        assert_eq!(d.iter().map(|d| d.to_string()).collect::<Vec<_>>(), ["2026-12-04", "2026-12-03", "2026-12-02"]);
    }

    #[test]
    fn interest_reports_oldest_first() {
        let v = json!([
            { "settlementDate": "2026-11-13", "currentShortPositionQuantity": 290000000.0, "averageDailyVolumeQuantity": 200000000.0, "daysToCoverQuantity": 1.45, "changePercent": 2.1 },
            { "settlementDate": "2024-12-13", "currentShortPositionQuantity": 279745590.0, "daysToCoverQuantity": 1.48 },
            { "settlementDate": "2025-01-15" }
        ]);
        let r = parse_interest(&v);
        assert_eq!(r.len(), 2);
        assert_eq!(r[0].date, "2024-12-13");
        assert_eq!(r[1].avg_daily_volume, Some(200000000.0));
    }
}

#[cfg(test)]
mod live {
    use super::*;

    /// Reads a real day and NVDA's short interest from FINRA: `cargo test --lib short_data::live -- --ignored`.
    #[tokio::test]
    #[ignore = "reads FINRA over the network"]
    async fn finra_answers() {
        let d = NaiveDate::from_ymd_opt(2026, 12, 2).unwrap();
        let Fetched::Day(rows) = fetch_day(d).await.unwrap() else { panic!("no file") };
        let day = day_of(d, &rows, "NVDA").unwrap();
        println!("{day:?} short% {:.2}", day.short / day.total * 100.0);
        assert!(day.short > 0.0 && day.total > day.short);
        let r = CLIENT.get().post(INTEREST_URL).header("Accept", "application/json")
            .json(&json!({ "compareFilters": [{ "fieldName": "symbolCode", "fieldValue": "NVDA", "compareType": "EQUAL" }],
                "dateRangeFilters": [{ "fieldName": "settlementDate", "startDate": "2025-12-01", "endDate": "2026-12-03" }], "limit": 200 }))
            .send().await.unwrap();
        let list = parse_interest(&r.json::<Value>().await.unwrap());
        println!("{} reports, last {:?}", list.len(), list.last());
        assert!(list.len() > 10);
        assert!(matches!(fetch_day(NaiveDate::from_ymd_opt(2026, 11, 26).unwrap()).await.unwrap(), Fetched::None), "Thanksgiving has no file");
    }
}
