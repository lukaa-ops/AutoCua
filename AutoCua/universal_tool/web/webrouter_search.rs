//! webrouter_search.rs: keyless web search through WebRouter
//! (https://github.com/Nimbleway/webrouter), an open source Python search
//! router. It is opt-in: the providers with no native web search use it only
//! when WEBROUTER_SEARCH is on and SPECSTREAM_API_KEY is not set (see
//! service.rs). It is an optional package (`pip install "webrouter>=0.19,<0.20"`,
//! Python 3.11+), imported at its first use like the other SDKs.
//!
//! The router is built with use_environment=False, so it reads no API key
//! from the environment and only its keyless backends run. Queries go to
//! Nimble first, then to the next keyless backend in WebRouter's order when
//! one fails or finds nothing.

use pyo3::exceptions::PyValueError;
use pyo3::prelude::*;
use serde_json::json;

use super::service::{import_from, kwargs, search_error, str_of};

/// Results asked for, and seconds WebRouter may spend on one search.
const MAX_RESULTS: u32 = 5;
const TIMEOUT_SECS: u32 = 20;

/// The text of an optional attribute, trimmed, or None when it is None or empty.
fn text_attr(item: &Bound<'_, PyAny>, name: &str) -> PyResult<Option<String>> {
    let value = item.getattr(name)?;
    if value.is_none() {
        return Ok(None);
    }
    let text: String = str_of(&value)?.extract()?;
    let trimmed = text.trim();
    Ok(if trimmed.is_empty() { None } else { Some(trimmed.to_owned()) })
}

/// Search with WebRouter's keyless backends and return the results as text,
/// in the `## Sources` shape SpecStream's answer uses. Only http(s) links are kept.
pub fn web_search<'py>(py: Python<'py>, query: &Bound<'py, PyAny>) -> PyResult<Bound<'py, PyAny>> {
    search_error(py, (|| {
        let raw_query: String = str_of(query)?.extract()?;
        let trimmed_query = raw_query.trim();
        if trimmed_query.is_empty() {
            return Err(PyValueError::new_err("Search query is empty"));
        }

        let router_class = import_from(py, "web_router", "WebRouter")?;
        let router = router_class.call((), Some(&kwargs(py, json!({ "use_environment": false }))?))?;
        let searched = router.call_method(
            "search",
            (trimmed_query,),
            Some(&kwargs(py, json!({ "max_results": MAX_RESULTS, "timeout": TIMEOUT_SECS, "data_apis": false }))?),
        );
        // Close the router's HTTP client whether or not the search worked.
        let closed = router.call_method0("close");
        let response = searched?;
        closed?;

        let mut lines = Vec::new();
        for item in response.getattr("results")?.try_iter()? {
            let item = item?;
            let Some(url) = text_attr(&item, "url")? else { continue };
            if !(url.starts_with("http://") || url.starts_with("https://")) {
                continue;
            }
            let header = match text_attr(&item, "title")? {
                Some(title) => format!("- [{title}]({url})"),
                None => format!("- {url}"),
            };
            let detail = match text_attr(&item, "description")? {
                Some(text) => Some(text),
                None => text_attr(&item, "content")?,
            };
            match detail {
                Some(text) => lines.push(format!("{header}\n  {text}")),
                None => lines.push(header),
            }
        }
        let text = if lines.is_empty() {
            "No web results found.".to_owned()
        } else {
            format!("## Sources\n{}", lines.join("\n"))
        };
        Ok(pyo3::types::PyString::new(py, &text).into_any())
    })())
}
