/*
 * Symbol identity — "EXCHANGE:TICKER", the full name the frontend keeps for
 * every chart, watchlist row and alert. Commands receive the full name and
 * hand providers both parts, so a provider listing the same ticker on two
 * exchanges (NSE:RELIANCE, BSE:RELIANCE) can tell them apart. Live events
 * carry the full name back.
 *
 * The fields are private: every `Symbol` went through the one normalisation
 * (trimmed, upper case), so two spellings of a symbol are always equal.
 */
use serde::{Deserialize, Deserializer, Serialize, Serializer};
use std::fmt;

/// One symbol: its exchange ("" for a bare ticker) and the provider ticker.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct Symbol {
    exchange: String,
    ticker: String,
}

/// Mark between a ticker and the last session of a closed listing of it
/// ("DRAM~20170623": Dataram Corp, the security that used DRAM until
/// 23/06/2017, data/listings.rs). No ticker holds it, so every lookup by
/// ticker (quotes, live bars, fundamentals) finds nothing for such a symbol.
pub const CLOSED_MARK: char = '~';

/// The symbol of the closed listing of `ticker` (app spelling) that ended on `last`.
pub fn closed_ticker(ticker: &str, last: chrono::NaiveDate) -> String {
    format!("{ticker}{CLOSED_MARK}{}", last.format("%Y%m%d"))
}

/// "DRAM~20170623" → ("DRAM", 23/06/2017); `None` for any other ticker.
pub fn split_closed(ticker: &str) -> Option<(&str, chrono::NaiveDate)> {
    let (base, last) = ticker.rsplit_once(CLOSED_MARK)?;
    let last = chrono::NaiveDate::parse_from_str(last, "%Y%m%d").ok().filter(|_| last.len() == 8)?;
    could_be_ticker(base).then_some((base, last))
}

/// See `Symbol::could_be_ticker`; also takes the source's spelling ("BACpB").
pub fn could_be_ticker(t: &str) -> bool {
    t.len() <= 20
        && t.starts_with(|c: char| c.is_ascii_alphanumeric())
        && t.chars().any(|c| c.is_ascii_alphabetic())
        && t.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '/'))
}

impl Symbol {
    /// "NASDAQ:AAPL" → (NASDAQ, AAPL); a bare "AAPL" → ("", AAPL). Uppercased.
    pub fn parse(symbol: &str) -> Self {
        let s = symbol.trim().to_uppercase();
        match s.split_once(':') {
            Some((exchange, ticker)) => Self { exchange: exchange.to_string(), ticker: ticker.to_string() },
            None => Self { exchange: String::new(), ticker: s },
        }
    }

    /// The same exchange with another ticker (a listing's earlier ticker).
    pub fn with_ticker(&self, ticker: &str) -> Self {
        Self { exchange: self.exchange.clone(), ticker: ticker.trim().to_uppercase() }
    }

    pub fn exchange(&self) -> &str {
        &self.exchange
    }

    pub fn ticker(&self) -> &str {
        &self.ticker
    }

    /// The ticker can name a listed security: letters, digits and `.` `-` `/`
    /// (share classes, preferreds, units), starting with a letter or a digit
    /// and holding a letter. A word with a space or a quote, or a number (a
    /// table's cells uploaded as a watchlist, #355), is never asked for.
    pub fn could_be_ticker(&self) -> bool {
        could_be_ticker(&self.ticker)
    }

    /// A closed listing ("NASDAQ:DRAM~20170623"): the symbol it used
    /// ("NASDAQ:DRAM") and its last session.
    pub fn closed(&self) -> Option<(Symbol, chrono::NaiveDate)> {
        let (base, last) = split_closed(&self.ticker)?;
        Some((Symbol { exchange: self.exchange.clone(), ticker: base.to_string() }, last))
    }
}

/// The full name ("NASDAQ:AAPL"; the bare ticker when no exchange).
impl fmt::Display for Symbol {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        if !self.exchange.is_empty() {
            f.write_str(&self.exchange)?;
            f.write_str(":")?;
        }
        f.write_str(&self.ticker)
    }
}

impl Serialize for Symbol {
    fn serialize<S: Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        s.collect_str(self)
    }
}

impl<'de> Deserialize<'de> for Symbol {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        Ok(Self::parse(&String::deserialize(d)?))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_full_and_bare() {
        let s = Symbol::parse(" nse:reliance ");
        assert_eq!((s.exchange(), s.ticker()), ("NSE", "RELIANCE"));
        assert_eq!(s.to_string(), "NSE:RELIANCE");
        let b = Symbol::parse("aapl");
        assert_eq!((b.exchange(), b.ticker()), ("", "AAPL"));
        assert_eq!(b.to_string(), "AAPL");
    }

    #[test]
    fn reads_and_writes_its_full_name() {
        let s = Symbol::parse("NSE:RELIANCE");
        assert_eq!(serde_json::to_string(&s).unwrap(), r#""NSE:RELIANCE""#);
        assert_eq!(serde_json::from_str::<Symbol>(r#""nse:reliance""#).unwrap(), s);
    }

    #[test]
    fn another_ticker_keeps_the_exchange() {
        let s = Symbol::parse("NASDAQ:META").with_ticker(" fb");
        assert_eq!(s.to_string(), "NASDAQ:FB");
    }

    #[test]
    fn closed_listing_names() {
        let last = chrono::NaiveDate::from_ymd_opt(2017, 6, 23).unwrap();
        assert_eq!(closed_ticker("DRAM", last), "DRAM~20170623");
        let s = Symbol::parse("nasdaq:dram~20170623");
        assert_eq!(s.closed(), Some((Symbol::parse("NASDAQ:DRAM"), last)));
        assert_eq!(split_closed("BAC/PB~20170623"), Some(("BAC/PB", last)));
        // No lookup by ticker takes it; a malformed date is no closed listing.
        assert!(!s.could_be_ticker());
        for t in ["DRAM", "DRAM~2017", "DRAM~20171340", "~20170623", "DRAM~2017-06-23"] {
            assert_eq!(split_closed(t), None, "{t}");
        }
    }

    #[test]
    fn tells_tickers_from_table_cells() {
        for t in ["AAPL", "BRK.B", "BAC/PB", "NASDAQ:MSFT", "X:BTCUSD", "C3IS", "DE40", "4DS"] {
            assert!(Symbol::parse(t).could_be_ticker(), "{t}");
        }
        for t in ["-2.5939832", "-", "7103565945", "\"PRICE", "AMERICAN DEPOSITARY SHARES", "(1)", "%", "", "SHARE)"] {
            assert!(!Symbol::parse(t).could_be_ticker(), "{t}");
        }
    }
}
