# Providers

ChimpChat supports four provider kinds. Configure them as `[[providers]]`
entries in `.chimpconfig`; each `[[models]]` entry references a provider by
name.

| Kind | API | Default base URL |
|---|---|---|
| `openai` | OpenAI Chat Completions | `https://api.openai.com/v1` |
| `openai-compatible` | OpenAI-compatible | none — you must set `base_url` |
| `gemini` | Google Gemini `generateContent` | `https://generativelanguage.googleapis.com/v1beta` |
| `anthropic` | Anthropic Messages | `https://api.anthropic.com` |

## OpenAI

```toml
[[providers]]
name = "openai"
kind = "openai"
env_vars = ["OPENAI_API_KEY"]

[[models]]
name = "gpt-4o"
provider = "openai"
model_id = "gpt-4o"
context_window = 128000
```

Supports streaming, tool calling, and usage reporting where the API provides
them.

## Anthropic (Claude)

```toml
[[providers]]
name = "anthropic"
kind = "anthropic"
env_vars = ["ANTHROPIC_API_KEY"]

[[models]]
name = "claude-sonnet"
provider = "anthropic"
model_id = "claude-sonnet-4-5"
context_window = 200000
```

Uses the Messages API with SSE streaming and tool use.

## Google Gemini

```toml
[[providers]]
name = "gemini"
kind = "gemini"
env_vars = ["GEMINI_API_KEY", "GOOGLE_API_KEY"]

[[models]]
name = "gemini-pro"
provider = "gemini"
model_id = "gemini-2.5-pro"
context_window = 1048576
```

## OpenAI-compatible endpoints

Any service implementing the OpenAI chat-completions schema works:

```toml
[[providers]]
name = "groq"
kind = "openai-compatible"
base_url = "https://api.groq.com/openai/v1"
env_vars = ["GROQ_API_KEY"]

[[models]]
name = "llama-3.3-70b"
provider = "groq"
model_id = "llama-3.3-70b-versatile"
```

Other examples: OpenRouter (`https://openrouter.ai/api/v1`), Together,
Fireworks, vLLM (`http://localhost:8000/v1`), llama.cpp
(`http://localhost:8080/v1`), LM Studio.

### Capability detection

Not every compatible endpoint supports identical features. ChimpChat:

- Uses SSE streaming when available; falls back to a single non-streaming
  request when `no_stream = true` or the endpoint doesn't stream.
- Sends tool definitions only when the model's capabilities allow; endpoints
  that reject `tools` will surface a clear provider error.
- Reads `usage` fields when present; `/tokens` and `/cost` show what is
  reported.

## Authentication

See [authentication](authentication.md). API-key auth is supported for all
providers. ChimpChat does not implement proprietary first-party CLI login
flows.

## Switching models

- `/modelnow NAME` inside the TUI.
- `--model NAME` at launch.
- `default_model` in `.chimpconfig`.
