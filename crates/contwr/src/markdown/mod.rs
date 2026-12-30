//! Markdown AST, GFM/math/alert reader, RaTeX formula renderer, Mermaid diagram renderer,
//! and customizable `MarkdownRenderer` built directly on `contwr` tokens.
//!
//! Parser/AST/tree modules adapted from MIT-licensed `ely-documents` (see `THIRD-PARTY.md`).

mod autolink;
mod build;
pub(crate) mod diagram;
mod flow;
mod front;
pub mod list_edit;
pub mod math;
pub mod mdast;
mod parser;
mod render;
mod shape;
mod tex;
mod tree;

pub use diagram::{Diagram, diagram_svg};
pub use math::{Latex, MathError, formula_svg};
pub use parser::{file_tree as markdown_tree, markdown_highlights};
pub use render::{MarkdownRenderer, stack};
pub use tree::{AlertKind, DocumentHeading, Inline, Node as MarkdownBlock, Reader as MarkdownReader, Style, alert, is_toc};

pub(crate) use diagram::{flatten, options as svg_options};
pub(crate) use parser::{math_inside, span, tree, walk};
