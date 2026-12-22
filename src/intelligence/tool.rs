//! An agent can ask about one identifier, never select a path or a session.
//! The grant is a weak reference to this particular sharing interval.
use super::*;
use crate::model::Provider;
use serde::Deserialize;
use serde_json::{Value, json};
use std::sync::Weak;

pub(crate) struct Sharing(Arc<Shared>);

impl Sharing {
    pub(super) fn new(state: Shared) -> Self {
        Self(Arc::new(state))
    }
    pub fn grant(&self, provider: Provider) -> Grant {
        Grant(Arc::downgrade(&self.0), provider)
    }
}

#[derive(Clone)]
pub(crate) struct Grant(Weak<Shared>, Provider);

impl PartialEq for Grant {
    fn eq(&self, other: &Self) -> bool {
        self.0.ptr_eq(&other.0) && self.1 == other.1
    }
}
impl Eq for Grant {}

pub(crate) fn tools() -> Value {
    json!({"tools":[{
        "name":"explore_code",
        "description":"Look up a symbol in the saved session folders. Definitions accepts a name fragment. References, callers and impact (direct calls or type uses, then their callers) require the exact unqualified name. Name matches can be ambiguous or incomplete. Verify before editing.",
        "annotations":{"readOnlyHint":true,"openWorldHint":false},
        "inputSchema":{"type":"object","properties":{
            "mode":{"type":"string","enum":["definitions","references","callers","impact"]},
            "symbol":{"type":"string","minLength":1,"maxLength":160}
        },"required":["mode","symbol"],"additionalProperties":false}
    }]})
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Query {
    mode: Mode,
    symbol: String,
}

impl Grant {
    pub(crate) fn answer(&self, params: Value) -> Result<String, String> {
        if params["name"] != "explore_code" {
            return Err("Unknown code tool".into());
        }
        let q: Query = serde_json::from_value(params["arguments"].clone())
            .map_err(|_| "Expected a mode and a symbol name")?;
        if !valid_name(&q.symbol) {
            return Err("Use a single unqualified identifier".into());
        }
        let revoked = "Code sharing has ended";
        let start = Instant::now();
        // Keep only the index state while querying, never the sharing grant.
        let shared = self.0.upgrade().ok_or(revoked)?.as_ref().clone();
        let index = {
            let state = shared.lock().unwrap();
            if state.busy {
                Err("The index is refreshing. Use the source files for now.")
            } else {
                state.index.clone().ok_or("Code index not ready")
            }
        };
        let results = index.map(|i| i.query(q.mode, &q.symbol, None, None));
        let report = results.as_ref().map(|r| r.report(q.mode, &q.symbol));
        let lookup = Lookup::new(
            Some(self.1),
            q.mode,
            &q.symbol,
            start.elapsed(),
            results.as_ref().ok(),
        );
        let mut state = shared.lock().unwrap();
        if self.0.strong_count() == 0 {
            return Err(revoked.into());
        }
        Arc::make_mut(&mut state.activity).record(lookup);
        report.map_err(|s| (*s).into())
    }
}
