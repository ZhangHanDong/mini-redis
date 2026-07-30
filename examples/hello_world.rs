//! 最小的 mini-redis 客户端示例。
//!
//! 这个例子只完成三件事：
//! 1. 异步连接服务器；
//! 2. 写入 `hello = world`；
//! 3. 再把 `hello` 读取回来。
//!
//! 先启动服务器：
//!
//!     RUST_LOG=mini_redis=debug cargo run --bin mini-redis-server
//!
//! 再在另一个终端运行：
//!
//!     RUST_LOG=mini_redis=debug cargo run --example hello_world

#![warn(rust_2018_idioms)]

use mini_redis::{clients::Client, Result};
use tracing_subscriber::EnvFilter;

const SERVER_ADDR: &str = "127.0.0.1:6379";
const KEY: &str = "hello";
const VALUE: &str = "world";

#[tokio::main]
async fn main() -> Result<()> {
    init_tracing();

    // `connect` 是异步操作：TCP 连接建立期间，当前任务可以让出执行权，
    // Tokio 工作线程能够继续执行其他已经就绪的任务。
    //
    // `?` 表示连接失败时立即结束 main，并把错误交给调用者报告。
    let mut client = Client::connect(SERVER_ADDR).await?;

    // Client 的命令方法需要 `&mut self`，因为一次请求会修改连接内部的
    // 读写缓冲区。`.await` 等待完整请求写出并收到服务器响应。
    client.set(KEY, VALUE.into()).await?;

    // Redis 中不存在的 key 不是异常，所以 `get` 返回
    // Result<Option<Bytes>>：
    //
    // - Err(error)：网络或协议失败；
    // - Ok(None)：命令成功，但 key 不存在；
    // - Ok(Some(value))：命令成功并取得值。
    match client.get(KEY).await? {
        Some(value) => {
            println!(
                "读取成功：{KEY} = {}",
                String::from_utf8_lossy(value.as_ref())
            );
        }
        None => {
            println!("读取成功，但 key `{KEY}` 不存在");
        }
    }

    // main 返回 Ok，随后 client 离开作用域，TcpStream 也随之关闭。
    Ok(())
}

/// 安装 tracing subscriber，才能看到 Client 内部产生的 span 和 event。
fn init_tracing() {
    // 设置 RUST_LOG 时使用用户给定的过滤规则；没有设置时，只打开
    // mini_redis 自己的 debug 日志，避免依赖库日志淹没课堂输出。
    let filter =
        EnvFilter::try_from_default_env().unwrap_or_else(|_| EnvFilter::new("mini_redis=debug"));

    // `try_init` 比 `init` 更适合可复用示例：如果进程已经安装了全局
    // subscriber，它只返回错误，不会因为重复初始化而 panic。
    let _ = tracing_subscriber::fmt()
        .with_env_filter(filter)
        .with_target(false)
        .try_init();
}
