//! Запросы и ответы, общие для CLI и MCP. Схемы строятся по тем же типам.

mod described;
mod request;
mod response;
mod tools;

pub use described::Described;
pub use request::{
    BatchItem, BatchRequest, CapabilitiesRequest, ChangeRequest, CompareRequest, ExportRequest,
    FolderRequest, InspectRequest, MergeRequest, ProposeRequest, ReadRequest, Request,
    SearchRequest, SnapshotRequest, SourceValue, SpellingRequest, TabsRequest, VerifyRequest,
};
pub use response::{
    ApplyResult, BatchResult, CapabilitiesResult, Checked, CompareResult, Decision, ErrorReport,
    ExportResult, ExportedFile, Features, FolderItem, FolderResult, FormatInfo, FunctionInfo,
    InspectResult, ItemResult, ItemStatus, Match, MergeResult, MergedFile, OcrInfo,
    OperationSummary, Preserved, PreviewImage, PreviewResult, ProposeResult, ReadResult, Response,
    SearchResult, SnapshotResult, SpellingMistake, SpellingResult, TabInfo, TabsResult,
    TemplateInfo, VerifyResult,
};
pub use tools::{Tool, tools};
