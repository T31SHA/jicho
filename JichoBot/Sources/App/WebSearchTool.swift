import Foundation

/// The Messages API web-search tool used by Mac chat and by Windows chat (`claude.rs`).
///
/// `web_search_20250305` is basic search. `web_search_20260209` adds dynamic filtering
/// and, unless `allowed_callers` is `["direct"]`, returns 400 for models that cannot
/// call tools from code. Both desktops stay on the basic tool so the same request works.
enum WebSearchTool {
    static let toolType = "web_search_20250305"
}
