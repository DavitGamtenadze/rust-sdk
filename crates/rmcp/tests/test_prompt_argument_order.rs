//! Prompt arguments derived from `Parameters<T>` should be listed in the
//! order the fields are declared, as clients render them in list order.
#![allow(dead_code)]

use rmcp::{
    ServerHandler,
    handler::server::wrapper::Parameters,
    model::{PromptMessage, Role},
    prompt,
};
use schemars::JsonSchema;
use serde::Deserialize;

#[derive(Debug, Clone)]
struct TestServer;

impl ServerHandler for TestServer {}

#[derive(Deserialize, JsonSchema)]
struct TranslateArgs {
    /// Text to translate
    text: String,
    /// Target language
    target_language: String,
    /// Optional source language
    source_language: Option<String>,
}

#[prompt]
async fn translate(
    _server: &TestServer,
    Parameters(_args): Parameters<TranslateArgs>,
) -> Vec<PromptMessage> {
    vec![PromptMessage::new_text(Role::User, "translate")]
}

#[test]
fn prompt_arguments_keep_declaration_order() {
    let prompt = translate_prompt_attr();
    let names: Vec<_> = prompt
        .arguments
        .expect("arguments derived from Parameters<T>")
        .into_iter()
        .map(|argument| argument.name)
        .collect();
    assert_eq!(names, ["text", "target_language", "source_language"]);
}

#[derive(Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
struct RenamedArgs {
    zip_code: String,
    #[serde(rename = "aaa")]
    house_number: Option<String>,
    country: String,
}

#[prompt]
async fn address(
    _server: &TestServer,
    Parameters(_args): Parameters<RenamedArgs>,
) -> Vec<PromptMessage> {
    vec![PromptMessage::new_text(Role::User, "address")]
}

#[test]
fn prompt_arguments_keep_declaration_order_with_serde_renames() {
    let names: Vec<_> = address_prompt_attr()
        .arguments
        .expect("arguments derived from Parameters<T>")
        .into_iter()
        .map(|argument| argument.name)
        .collect();
    assert_eq!(names, ["zipCode", "aaa", "country"]);
}
