//! Qt-free core of texio: documents, LaTeX source helpers, project detection and settings.

pub mod completion;
pub mod document;
pub mod git;
pub mod highlight;
pub mod latex;
pub mod outline;
pub mod paths;
pub mod project;
pub mod remote;
pub mod settings;
pub mod tree;
pub mod update;

pub use document::Document;
pub use settings::Settings;
