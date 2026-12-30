use crate::{activity::reports::Scope, eval, history::traffic, infra::paths::Paths};
use anyhow::Result;
use serde_json::{Value, json};

/// What evaluations used in the range of a report that shows it beside its total.
pub(super) fn evaluations(paths: &Paths, scope: &Scope) -> Result<Option<Value>> {
    if matches!(scope.history.as_str(), "sessions" | "models")
        || [
            &scope.app,
            &scope.project,
            &scope.thread,
            &scope.window,
            &scope.content,
            &scope.direction,
            &scope.state,
            &scope.search,
            &scope.signal,
        ]
        .iter()
        .any(|v| !v.is_empty())
    {
        return Ok(None);
    }
    // The report itself refuses a scope without a range.
    let (Some(&start), Some(&end)) = (scope.edges.first(), scope.edges.last()) else {
        return Ok(None);
    };
    let usage = eval::history::usage(paths, start, end, &scope.model, &scope.computer)?;
    let Some(mut usage) = usage else {
        return Ok(None);
    };
    let gateway = traffic::bytes(paths, start, end, &scope.model, &scope.computer)?;
    let counted = |name: &str| usage[name].as_i64().unwrap_or_default();
    usage["combinedWireBytes"] = json!(gateway + counted("sent") + counted("received"));
    Ok(Some(usage))
}

pub(super) fn include_evaluations(usage: Option<Value>, result: &mut Value) {
    let Some(mut usage) = usage else {
        return;
    };
    usage["sessionMissing"] = json!(result["total"]["missing"].as_u64().unwrap_or(0));
    usage["combinedTokens"] = json!(
        result["total"]["tokens"].as_u64().unwrap_or(0) + usage["tokens"].as_u64().unwrap_or(0)
    );
    result["evaluation"] = usage;
}
