//! 用独立进程观察 `panic = "unwind"` 与 `panic = "abort"` 的差异。
//!
//! 这不是吞吐 benchmark。它展示的是发布配置会不会改变 Tokio task 的
//! 故障边界：unwind 时 panic 会变成 `JoinError`，abort 时整个进程终止。

struct DropProbe(&'static str);

impl Drop for DropProbe {
    fn drop(&mut self) {
        eprintln!("drop: {}", self.0);
    }
}

#[tokio::main]
async fn main() {
    let task = tokio::spawn(async {
        let _probe = DropProbe("panicking task");
        panic!("injected task panic");
    });

    match task.await {
        Ok(()) => println!("task completed"),
        Err(error) => println!("process survived; task failed: {error}"),
    }

    println!("main reached the end");
}
