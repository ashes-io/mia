## 修复方案 · Fix plan

`stream.rs` 在收到 **半个 UTF-8 字符** 时会 panic。The decoder now keeps the
incomplete tail and waits for the next chunk, so 中文与 English 混排也不会断开。

1. 缓存不完整的字节 (buffer the partial bytes)
2. 只解码完整前缀 (decode the valid prefix only)

```rust
/// 返回已完整的文本，余下字节留给下一个分片。
fn drain_utf8(buf: &mut Vec<u8>) -> String {
    let valid = match std::str::from_utf8(buf) {
        Ok(text) => text.len(),
        Err(error) => error.valid_up_to(),
    };
    let text = buf.drain(..valid).collect::<Vec<u8>>();
    String::from_utf8(text).expect("checked prefix")
}
```

| 检查 Check | 结果 Result |
| --- | --- |
| `cargo test` | ✅ 128 passed |
| 截断的流 truncated stream | 已覆盖 covered |

> 下一步：等待你的批准后再推送。Waiting for approval before pushing.
