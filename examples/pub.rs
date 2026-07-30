//! 向 mini-redis 的 pub/sub channel 发布一条消息。
//!
//! 先启动服务器：
//!
//!     RUST_LOG=mini_redis=debug cargo run --bin mini-redis-server
//!
//! 再启动订阅者：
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
const MESSAGE: &str = "bar";

#[tokio::main]
async fn main() -> Result<()> {
    init_tracing();

    // 发布者使用普通 Client。这个连接仍然可以继续执行 GET、SET、PING
    // 等普通命令，不会进入 Subscriber 的受限状态。
    let mut client = Client::connect(SERVER_ADDR).await?;

    // PUBLISH 的返回值不是“成功发布的消息数”，而是服务器执行命令时
    // 正在监听这个 channel 的订阅者数量。
    //
    // 即使返回 0，这条 Redis 命令仍然执行成功；它表示当前无人订阅。
    let subscriber_count = client.publish(CHANNEL, MESSAGE.into()).await?;

    println!("已向 channel `{CHANNEL}` 发布 `{MESSAGE}`；当时有 {subscriber_count} 个订阅者");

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
