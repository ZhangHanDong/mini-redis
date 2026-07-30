//! 订阅 mini-redis channel，并等待一条消息。
//!
//! 先启动服务器：
//!
//!     RUST_LOG=mini_redis=debug cargo run --bin mini-redis-server
//!
//! 再启动本例：
//!
//!     cargo run --example sub
//!
//! 最后在第三个终端发布消息：
//!
//!     cargo run --example pub

#![warn(rust_2018_idioms)]

use mini_redis::{clients::Client, Result};
use tracing_subscriber::EnvFilter;

const SERVER_ADDR: &str = "127.0.0.1:6379";
const CHANNEL: &str = "foo";

#[tokio::main]
async fn main() -> Result<()> {
    init_tracing();

    let client = Client::connect(SERVER_ADDR).await?;

    // `subscribe` 消耗普通 Client，并返回 Subscriber：
    //
    //     Client --subscribe(self)--> Subscriber
    //
    // 这是一个类型状态转换。连接进入订阅模式后，服务器只允许它继续
    // 执行订阅相关操作；Rust 类型系统也不再暴露 GET、SET、PUBLISH。
    let mut subscriber = client.subscribe(vec![CHANNEL.to_owned()]).await?;

    println!("正在等待 channel `{CHANNEL}` 的下一条消息……");

    // 这里会异步等待，不会阻塞整个 Tokio 工作线程。
    //
    // 返回 Result<Option<Message>>：
    // - Err(error)：网络或协议发生错误；
    // - Ok(None)：服务器正常关闭了这个订阅连接；
    // - Ok(Some(message))：收到一条消息。
    match subscriber.next_message().await? {
        Some(message) => {
            println!(
                "收到 [{}] {}",
                message.channel,
                String::from_utf8_lossy(message.content.as_ref())
            );
        }
        None => {
            println!("服务器关闭了订阅连接");
        }
    }

    // 本示例只接收一条消息，因此到这里就退出。需要持续接收时，可以
    // 使用 while let 循环；需要同时等待其他事件时，则使用 select!。
    Ok(())
}

fn init_tracing() {
    let filter =
        EnvFilter::try_from_default_env().unwrap_or_else(|_| EnvFilter::new("mini_redis=debug"));

    let _ = tracing_subscriber::fmt()
        .with_env_filter(filter)
        .with_target(false)
        .try_init();
}
