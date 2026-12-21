//! An agent can ask about one identifier, never select a path or a session.
//! The grant is a weak reference to this particular sharing interval.
use super::*;
use serde::Deserialize;
use serde_json::{Value, json};
use std::sync::Weak;

pub(crate) struct Sharing(Arc<Shared>);

impl Sharing {
    pub(super) fn new(state: Shared) -> Self {
        Self(Arc::new(state))
    }
    pub fn grant(&self) -> Grant {
        Grant(Arc::downgrade(&self.0))
    }
}

#[derive(Clone)]
pub(crate) struct Grant(Weak<Shared>);

impl PartialEq for Grant {
    fn eq(&self, other: &Self) -> bool {
        self.0.ptr_eq(&other.0)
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
        let index = {
            let state = self.0.upgrade().ok_or(revoked)?;
            let state = state.lock().unwrap();
            if state.busy {
                return Err("The index is refreshing. Use the source files for now.".into());
            }
            state.index.clone().ok_or("Code index not ready")?
        };
        let report = index
            .query(q.mode, &q.symbol, None, None)
            .report(q.mode, &q.symbol);
        if self.0.strong_count() == 0 {
            return Err(revoked.into());
        }
        Ok(report)
    }
}
