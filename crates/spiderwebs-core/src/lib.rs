//! SpiderWebs core: everything about a site that does not depend on the interface.
//!
//! - [`site`]: load a folder of Markdown pages, resolve `[[links]]`, page levels, health checks
//! - [`render`]: Markdown to HTML, allowing only web-safe content
//! - [`inbox`]: turn dated notes (the Fernie Daily Telegram) into draft pages and posts
//! - [`build`]: write the finished website to a folder

pub mod build;
pub mod example;
pub mod frontmatter;
pub mod inbox;
pub mod links;
pub mod render;
pub mod site;

pub use site::{Issue, Page, Site, SiteConfig, Target};
