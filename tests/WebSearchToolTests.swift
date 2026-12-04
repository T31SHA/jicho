import Foundation

@main
enum WebSearchToolTests {
    static func main() {
        precondition(WebSearchTool.toolType == "web_search_20250305", WebSearchTool.toolType)
        precondition(!WebSearchTool.toolType.contains("20260209"))
        print("ok")
    }
}
