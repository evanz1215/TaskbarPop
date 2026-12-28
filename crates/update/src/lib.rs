//! 自動更新：檢查、下載、核對與啟動安裝檔。

pub mod addresses;
pub mod client;
pub mod conditions;
pub mod crypto;
pub mod manifest;
pub mod service;
pub mod state;
#[cfg(test)]
mod testing;
pub mod web;

use std::io;

/// 更新途中的問題。
#[derive(Debug)]
pub enum Problem {
    /// 連不上、逾時、傳到一半中斷，或伺服器沒有給檔案；不算意外。
    Network(String),
    /// 內容不能相信。
    Invalid(String),
    /// 這台電腦的問題，例如磁碟滿了。
    Local(io::Error),
    Cancelled,
}

impl std::fmt::Display for Problem {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Problem::Network(text) | Problem::Invalid(text) => f.write_str(text),
            Problem::Local(error) => error.fmt(f),
            Problem::Cancelled => f.write_str("Cancelled."),
        }
    }
}

impl From<io::Error> for Problem {
    fn from(error: io::Error) -> Self {
        Problem::Local(error)
    }
}
