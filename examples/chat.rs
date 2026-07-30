//! 使用 mini-redis pub/sub 实现的最小聊天室。
//!
//! 这个例子综合演示：
//!
//! - 为什么发布和订阅需要两条连接；
//! - 如何异步读取终端输入；
//! - 如何用 `tokio::select!` 同时等待输入、订阅消息和 Ctrl-C；
//! - 如何使用 `?` 传播网络、协议和标准输入错误。
//!
//! 先启动服务器：
//!
//!     RUST_LOG=mini_redis=debug cargo run --bin mini-redis-server
//!
//! 再打开两个终端，加入同一个房间：
//!
//!     cargo run --example chat -- alice classroom
//!     cargo run --example chat -- bob classroom
//!
//! 输入 `/quit` 或按 Ctrl-C 退出。

#![warn(rust_2018_idioms)]

use std::env;

use mini_redis::{clients::Client, Result};
use tokio::io::{self, AsyncBufReadExt, BufReader};
use tracing_subscriber::EnvFilter;

const SERVER_ADDR: &str = "127.0.0.1:6379";
const DEFAULT_USER: &str = "anonymous";
const DEFAULT_CHANNEL: &str = "classroom";

#[tokio::main]
async fn main() -> Result<()> {
    init_tracing();

    // 用命令行参数区分聊天用户和房间。缺少参数时使用默认值，方便直接
    // `cargo run --example chat` 运行。
    let mut args = env::args().skip(1);
    let username = args.next().unwrap_or_else(|| DEFAULT_USER.to_owned());
    let channel = args.next().unwrap_or_else(|| DEFAULT_CHANNEL.to_owned());

    // 订阅连接在调用 subscribe 后会从 Client 变成 Subscriber。
    // Subscriber 只能执行订阅相关操作，不能再调用 publish。
    let subscriber_client = Client::connect(SERVER_ADDR).await?;
    let mut subscriber = subscriber_client.subscribe(vec![channel.clone()]).await?;

    // 因此聊天室需要第二条独立连接专门发布消息。这不是为了提高性能，
    // 而是 Redis pub/sub 协议状态以及 Client 类型状态共同施加的约束。
    let mut publisher = Client::connect(SERVER_ADDR).await?;

    // tokio::io::stdin() 提供异步标准输入。BufReader 把零散字节缓冲起来，
    // `lines()` 再把字节流转换成逐行输入。
    let stdin = io::stdin();
    let mut lines = BufReader::new(stdin).lines();

    println!("用户 `{username}` 已进入房间 `{channel}`");
    println!("输入消息后按回车发送；输入 /quit 或按 Ctrl-C 退出");

    loop {
        // select! 同时创建并轮询三个 future。谁先就绪，就执行谁的分支；
        // 本轮其他尚未完成的 future 会被取消，下一轮重新创建。
        tokio::select! {
            line = lines.next_line() => {
                // `next_line` 的外层 Result 表示读取是否失败，Option 表示
                // 标准输入是否到达 EOF。
                let Some(line) = line? else {
                    println!("标准输入已关闭，退出聊天室");
                    break;
                };

                let text = line.trim();

                if text == "/quit" {
                    println!("收到 /quit，退出聊天室");
                    break;
                }

                // 空行不发布，避免制造没有内容的聊天消息。
                if text.is_empty() {
                    continue;
                }

                let payload = format!("{username}: {text}");

                // publish 会等待请求写入和服务器响应。返回值是执行命令时
                // 的订阅者数量，不保证所有订阅者最终都成功处理了消息。
                let subscriber_count = publisher
                    .publish(&channel, payload.into())
                    .await?;

                if subscriber_count == 0 {
                    println!("当前没有订阅者收到这条消息");
                }
            }

            message = subscriber.next_message() => {
                match message? {
                    Some(message) => {
                        println!(
                            "[{}] {}",
                            message.channel,
                            String::from_utf8_lossy(message.content.as_ref())
                        );
                    }
                    None => {
                        // None 不是协议解析错误，而是服务器正常关闭连接。
                        println!("服务器关闭了订阅连接");
                        break;
                    }
                }
            }

            signal = tokio::signal::ctrl_c() => {
                // ctrl_c 本身也可能安装失败，所以不能直接忽略其 Result。
                signal?;
                println!("收到 Ctrl-C，退出聊天室");
                break;
            }
        }
    }

    // publisher 和 subscriber 在这里离开作用域。它们持有的 TcpStream
    // 随之关闭，服务器端对应的 connection task 将观察到 EOF 并退出。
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
