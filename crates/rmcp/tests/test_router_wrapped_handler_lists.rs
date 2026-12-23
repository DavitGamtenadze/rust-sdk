#![cfg(all(feature = "client", feature = "server", not(feature = "local")))]
//! `Router` forwards a `prompts/get` (and, with `transparent_when_not_found`, a
//! `tools/call`) it has no route for to the handler it wraps. The matching list
//! must then show what that handler serves, or a client never learns that the
//! prompt or tool exists.
use std::sync::Arc;

use rmcp::{
    ErrorData, RoleServer, ServerHandler, ServiceError, ServiceExt,
    handler::server::router::{Router, prompt::PromptRoute, tool::ToolRoute},
    model::{
        CallToolRequestParams, CallToolResponse, CallToolResult, ContentBlock, ErrorCode,
        GetPromptRequestParams, GetPromptResponse, GetPromptResult, ListPromptsResult,
        ListToolsResult, PaginatedRequestParams, Prompt, PromptMessage, Role, ServerCapabilities,
        ServerConfig, Tool,
    },
    service::RequestContext,
};

/// A handler that serves one prompt and one tool of its own.
struct HandlerWithOwnPromptAndTool;

impl ServerHandler for HandlerWithOwnPromptAndTool {
    fn get_info(&self) -> ServerConfig {
        ServerConfig::new(
            ServerCapabilities::builder()
                .enable_prompts()
                .enable_tools()
                .build(),
        )
    }

    async fn list_prompts(
        &self,
        _request: Option<PaginatedRequestParams>,
        _context: RequestContext<RoleServer>,
    ) -> Result<ListPromptsResult, ErrorData> {
        Ok(ListPromptsResult::with_all_items(vec![Prompt::new(
            "handler-prompt",
            Some("a prompt of the wrapped handler"),
            None,
        )]))
    }

    async fn get_prompt(
        &self,
        request: GetPromptRequestParams,
        _context: RequestContext<RoleServer>,
    ) -> Result<GetPromptResponse, ErrorData> {
        assert_eq!(request.name, "handler-prompt");
        Ok(GetPromptResult::new(vec![PromptMessage::new_text(
            Role::User,
            "from the handler",
        )])
        .into())
    }

    async fn list_tools(
        &self,
        _request: Option<PaginatedRequestParams>,
        _context: RequestContext<RoleServer>,
    ) -> Result<ListToolsResult, ErrorData> {
        Ok(ListToolsResult::with_all_items(vec![Tool::new(
            "handler-tool",
            "a tool of the wrapped handler",
            Arc::new(Default::default()),
        )]))
    }

    async fn call_tool(
        &self,
        request: CallToolRequestParams,
        _context: RequestContext<RoleServer>,
    ) -> Result<CallToolResponse, ErrorData> {
        assert_eq!(request.name, "handler-tool");
        Ok(CallToolResult::success(vec![ContentBlock::text("from the handler")]).into())
    }
}

fn router_tool() -> ToolRoute<HandlerWithOwnPromptAndTool> {
    ToolRoute::new_dyn(
        Tool::new("router-tool", "a routed tool", Arc::new(Default::default())),
        |_context| Box::pin(async { Ok(CallToolResult::default().into()) }),
    )
}

fn router_prompt() -> PromptRoute<HandlerWithOwnPromptAndTool> {
    PromptRoute::new_dyn(
        Prompt::new("router-prompt", Some("a routed prompt"), None),
        |_context| Box::pin(async { Ok(GetPromptResult::default().into()) }),
    )
}

async fn connect(
    router: Router<HandlerWithOwnPromptAndTool>,
) -> rmcp::service::RunningService<rmcp::RoleClient, ()> {
    let (server_transport, client_transport) = tokio::io::duplex(4096);
    tokio::spawn(async move {
        let server = router.serve(server_transport).await.unwrap();
        let _ = server.waiting().await;
    });
    ().serve(client_transport).await.unwrap()
}

fn names<T>(items: &[T], name: impl Fn(&T) -> &str) -> Vec<String> {
    items.iter().map(|item| name(item).to_owned()).collect()
}

/// The usual case: tools are routed, prompts are left to the handler.
#[tokio::test]
async fn prompts_of_the_wrapped_handler_are_listed() {
    let client = connect(Router::new(HandlerWithOwnPromptAndTool).with_tool(router_tool())).await;

    // The router forwards `prompts/get` for a prompt it has no route for...
    let prompt = client
        .get_prompt(GetPromptRequestParams::new("handler-prompt"))
        .await
        .expect("the handler's prompt is served");
    assert_eq!(prompt.messages.len(), 1);

    // ...so `prompts/list` has to show that prompt.
    let listed = names(&client.list_all_prompts().await.unwrap(), |p| &p.name);
    client.cancel().await.unwrap();
    assert_eq!(
        listed,
        ["handler-prompt"],
        "prompts/list must show the prompt that prompts/get serves"
    );
}

/// With a routed prompt as well, both are served, so both must be listed.
#[tokio::test]
async fn routed_and_handler_prompts_are_both_listed() {
    let client = connect(
        Router::new(HandlerWithOwnPromptAndTool)
            .with_tool(router_tool())
            .with_prompt(router_prompt()),
    )
    .await;

    for name in ["handler-prompt", "router-prompt"] {
        client
            .get_prompt(GetPromptRequestParams::new(name))
            .await
            .unwrap_or_else(|error| panic!("{name} is served: {error}"));
    }

    let mut listed = names(&client.list_all_prompts().await.unwrap(), |p| &p.name);
    listed.sort();
    client.cancel().await.unwrap();
    assert_eq!(
        listed,
        ["handler-prompt", "router-prompt"],
        "prompts/list must show every prompt that prompts/get serves"
    );
}

/// `transparent_when_not_found` makes the router forward a `tools/call` it has
/// no route for. The tools it then serves must be listed as well.
#[tokio::test]
async fn tools_of_the_wrapped_handler_are_listed_when_calls_are_forwarded() {
    let mut router = Router::new(HandlerWithOwnPromptAndTool).with_tool(router_tool());
    router.tool_router.transparent_when_not_found = true;
    let client = connect(router).await;

    for name in ["handler-tool", "router-tool"] {
        client
            .call_tool(CallToolRequestParams::new(name))
            .await
            .unwrap_or_else(|error| panic!("{name} is served: {error}"));
    }

    let mut listed = names(&client.list_all_tools().await.unwrap(), |t| &t.name);
    listed.sort();
    client.cancel().await.unwrap();
    assert_eq!(
        listed,
        ["handler-tool", "router-tool"],
        "tools/list must show every tool that tools/call serves"
    );
}

/// A handler that declares prompts and tools but keeps the default lists.
struct HandlerWithDefaultLists;

impl ServerHandler for HandlerWithDefaultLists {
    fn get_info(&self) -> ServerConfig {
        ServerConfig::new(
            ServerCapabilities::builder()
                .enable_prompts()
                .enable_tools()
                .build(),
        )
    }
}

/// The default lists have one page, so a cursor the server never issued is an
/// error, also when the router forwards the list request.
#[tokio::test]
async fn unissued_cursor_is_rejected_by_default_lists() {
    let mut router = Router::new(HandlerWithDefaultLists);
    router.tool_router.transparent_when_not_found = true;
    let (server_transport, client_transport) = tokio::io::duplex(4096);
    tokio::spawn(async move {
        let server = router.serve(server_transport).await.unwrap();
        let _ = server.waiting().await;
    });
    let client = ().serve(client_transport).await.unwrap();

    let request =
        || Some(PaginatedRequestParams::default().with_cursor(Some("never-issued".into())));
    let prompts = client.list_prompts(request()).await.map(|_| ());
    let tools = client.list_tools(request()).await.map(|_| ());
    let first_page = client.list_prompts(None).await;
    client.cancel().await.unwrap();

    for (method, result) in [("prompts/list", prompts), ("tools/list", tools)] {
        match result {
            Err(ServiceError::McpError(error)) => {
                assert_eq!(error.code, ErrorCode::INVALID_PARAMS, "{method}")
            }
            other => panic!("{method} must reject the cursor, got {other:?}"),
        }
    }
    assert!(first_page.unwrap().prompts.is_empty());
}
