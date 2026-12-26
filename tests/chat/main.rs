//! The chat as an application uses it: opening conversations, sending and reading messages, and what each change
//! leaves in the database.

mod appending;
mod archiving;
mod broadcasts;
mod calls;
mod common;
mod concurrency;
mod counting;
mod exporting;
mod files;
mod forgetting;
mod history;
#[cfg(feature = "mcp")]
mod languages;
#[cfg(feature = "mcp")]
mod mcp;
mod measuring;
mod members;
mod opening;
mod order;
#[cfg(feature = "ui")]
mod pages;
mod pins;
mod preferences;
mod presence;
mod reactions;
mod realtime;
mod requests;
mod retention;
mod routes;
mod schema;
mod searching;
mod sending;
mod status;
mod syncing;
mod web;
#[cfg(feature = "webhooks")]
mod webhooks;
