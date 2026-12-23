# Custom Endpoints

ChimpChat is not tied to one provider. Any endpoint that speaks a supported
API can be added through `.chimpconfig`.

## OpenAI-compatible servers

Works with Groq, OpenRouter, Together, Fireworks, Ollama (via its OpenAI
shim), vLLM, llama.cpp, LM Studio, and similar services.

```toml
[[providers]]
name = "my-server"
kind = "openai-compatible"
base_url = "https://your-endpoint.example.com/v1"
credential = "my-server-key"        # keyring account name
env_vars = ["MY_SERVER_API_KEY"]    # env vars tried first
timeout_secs = 60
no_stream = false
```

`base_url` should be the API root including the version path (e.g. `/v1`).
ChimpChat appends `/chat/completions`.

### Validation

- `base_url` must parse as an `http`/`https` URL.
- Connection failures produce a clear provider error, not a crash.
- Plain HTTP is permitted (needed for localhost servers); prefer HTTPS for
  remote endpoints.

## Self-hosted models

For llama.cpp / vLLM / Ollama:

```toml
[[providers]]
name = "local-llm"
kind = "openai-compatible"
base_url = "http://127.0.0.1:8080/v1"
no_stream = true    # set if your server lacks SSE

[[models]]
name = "local"
provider = "local-llm"
model_id = "local-model"
context_window = 8192
```

If the server requires no authentication, leave `credential` unset and
`env_vars` empty; ChimpChat will send no `Authorization` header. Some servers
still expect *some* bearer token — set a dummy env var if needed.

## Custom headers

```toml
headers = [["X-Tenant", "acme"], ["X-Request-Source", "chimpchat"]]
```

Values may reference environment variables as `${VAR_NAME}`.

## Timeouts and streaming

- `timeout_secs` bounds each HTTP request.
- `no_stream = true` forces a single request/response instead of SSE — useful
  for minimal servers.
- If streaming breaks mid-response, the partial text is preserved and the
  error is reported; the conversation is not corrupted.

## Capability matrix

| Feature | openai | openai-compatible | gemini | anthropic |
|---|---|---|---|---|
| Streaming | yes | yes* | yes | yes |
| Tool calling | yes | yes* | yes | yes |
| Usage reporting | yes | varies | yes | yes |

`*` depends on the endpoint; configure `no_stream` and model
`capabilities` accordingly.
