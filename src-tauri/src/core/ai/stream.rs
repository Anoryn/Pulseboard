//! Decode OpenAI-compatible SSE independently of TCP and HTTP chunk boundaries.

use serde_json::Value;

pub(super) const MAX_SUMMARY_CHARS: usize = 3000;
pub(super) type OnDelta<'a> = dyn FnMut(&str) -> Result<(), String> + 'a;

#[derive(Default)]
pub(super) struct ChatStream {
    pending: Vec<u8>,
    data: String,
    summary: String,
    chars: usize,
    finished: bool,
    done: bool,
}

impl ChatStream {
    pub(super) fn done(&self) -> bool {
        self.done
    }

    pub(super) fn push(&mut self, bytes: &[u8], send: &mut OnDelta<'_>) -> Result<(), String> {
        for part in bytes.split_inclusive(|&b| b == b'\n') {
            self.pending.extend_from_slice(part);
            if !part.ends_with(b"\n") {
                continue;
            }
            let line = std::str::from_utf8(&self.pending)
                .map_err(|_| "本地模型返回的文本编码无效")?
                .trim_end_matches(['\r', '\n']);
            if line.is_empty() {
                self.dispatch(send)?;
            } else if let Some(data) = line.strip_prefix("data:") {
                self.data.push_str(data.strip_prefix(' ').unwrap_or(data));
                self.data.push('\n');
            }
            self.pending.clear();
            if self.done {
                break;
            }
        }
        Ok(())
    }

    fn dispatch(&mut self, send: &mut OnDelta<'_>) -> Result<(), String> {
        let data = self.data.trim();
        if data.is_empty() {
            self.data.clear();
            return Ok(());
        }
        if data == "[DONE]" {
            self.done = true;
            return Ok(());
        }
        let event: Value =
            serde_json::from_str(data).map_err(|e| format!("无法解析本地模型的流式响应: {e}"))?;
        self.data.clear();
        if let Some(error) = event.get("error").filter(|v| !v.is_null()) {
            let message = error["message"]
                .as_str()
                .or(error.as_str())
                .unwrap_or("未知错误");
            return Err(format!("本地模型生成失败：{}", super::clip(message, 300)));
        }
        let choice = &event["choices"][0];
        if let Some(reason) = choice["finish_reason"].as_str() {
            if reason == "error" {
                return Err("本地模型生成失败，请重新生成".into());
            }
            self.finished |= !reason.is_empty();
        }
        // Skip role, reasoning, usage and heartbeat events. Only emit visible text.
        if let Some(content) = choice["delta"]["content"].as_str() {
            let delta: String = content
                .chars()
                .take(MAX_SUMMARY_CHARS - self.chars)
                .collect();
            if !delta.is_empty() {
                send(&delta)?;
                self.chars += delta.chars().count();
                self.summary.push_str(&delta);
            }
        }
        Ok(())
    }

    pub(super) fn finish(self) -> Result<String, String> {
        if !self.done && !self.finished {
            return Err("本地模型的输出意外中断，请重新生成".into());
        }
        let summary = self.summary.trim();
        if summary.is_empty() {
            return Err("本地模型返回了空内容".into());
        }
        Ok(summary.to_string())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn streams_utf8_across_boundaries_before_completion() {
        let mut stream = ChatStream::default();
        let mut updates = vec![];
        let events = concat!(
            ": keepalive\r\n\r\n",
            "data: {\"choices\":[{\"delta\":{\"role\":\"assistant\",\"reasoning_content\":\"隐藏\"}}]}\n\n",
            "data: {\"choices\":\r\ndata: [{\"delta\":{\"content\":\"进度\"}}]}\r\n\r\n",
        );
        for byte in events.as_bytes() {
            stream
                .push(&[*byte], &mut |s| {
                    updates.push(s.to_owned());
                    Ok(())
                })
                .unwrap();
        }
        assert_eq!(updates, ["进度"]);
        stream
            .push(
                "data: {\"choices\":[{\"delta\":{\"content\":\" 🟢\"}}]}\n\ndata: [DONE]\n\n"
                    .as_bytes(),
                &mut |s| {
                    updates.push(s.to_owned());
                    Ok(())
                },
            )
            .unwrap();
        assert_eq!(updates, ["进度", " 🟢"]);
        assert_eq!(stream.finish().unwrap(), "进度 🟢");
    }

    #[test]
    fn incomplete_invalid_and_empty_responses_do_not_succeed() {
        let mut stream = ChatStream::default();
        stream
            .push(
                b"data: {\"choices\":[{\"delta\":{\"content\":\"partial\"}}]}\n\n",
                &mut |_| Ok(()),
            )
            .unwrap();
        assert!(stream.finish().unwrap_err().contains("中断"));
        for invalid in [
            "data: not-json\n\n",
            "data: {\"error\":{\"message\":\"busy\"}}\n\n",
            "data: {\"choices\":[{\"finish_reason\":\"error\"}]}\n\n",
        ] {
            assert!(ChatStream::default()
                .push(invalid.as_bytes(), &mut |_| Ok(()))
                .is_err());
        }
        let mut empty = ChatStream::default();
        empty.push(b"data: [DONE]\n\n", &mut |_| Ok(())).unwrap();
        assert!(empty.finish().unwrap_err().contains("空内容"));
    }

    #[test]
    fn finish_reason_and_character_limit_apply_to_preview_and_result() {
        let mut stream = ChatStream::default();
        let content = "项".repeat(MAX_SUMMARY_CHARS + 1);
        let data = format!("data: {{\"choices\":[{{\"delta\":{{\"content\":\"{content}\"}},\"finish_reason\":\"stop\"}}]}}\n\n");
        let mut preview = String::new();
        stream
            .push(data.as_bytes(), &mut |s| {
                preview.push_str(s);
                Ok(())
            })
            .unwrap();
        assert_eq!(preview.chars().count(), MAX_SUMMARY_CHARS);
        assert_eq!(stream.finish().unwrap(), preview);
    }
}
