# Firecrawl Integration

ChimpChat can research the web through the
[Firecrawl](https://docs.firecrawl.dev/) **v2** API. It is optional: without
it, chat, file tools, and command execution work normally.

## Setup

1. Get an API key at <https://firecrawl.dev>.
2. Configure in `.chimpconfig`:

```toml
[firecrawl]
api_key_credential = "firecrawl-main"   # keyring account, or:
env_vars = ["FIRECRAWL_API_KEY"]        # env var (recommended)
search_limit = 5
max_content_chars = 20000
```

Or simply `export FIRECRAWL_API_KEY=fc-...` — `env_vars` is checked even
without a `[firecrawl]` section only if the section exists; add the section
with `env_vars` to enable.

3. Verify: `chimpchat --doctor` reports Firecrawl connectivity, or use
   `/web` in the TUI.

## What it does

Two tools are exposed to the model when Firecrawl is configured:

- `web_search` — `POST /v2/search` with the query; returns titles, URLs,
  descriptions, and optionally scraped markdown.
- `scrape_url` — `POST /v2/scrape`; returns page markdown and metadata
  (title, source URL).

Results carry source attribution (title + URL). The model is instructed to
distinguish sourced information from its own reasoning and not to fabricate
sources.

## Behavior on failure

- Missing/invalid key: `/web` and `--doctor` report it; chat continues.
- API errors: surfaced as tool errors to the model, which can fall back to
  its own knowledge or tell you research is unavailable.
- ChimpChat never crashes because Firecrawl failed.

## Endpoints used

- `POST {base}/v2/search`
- `POST {base}/v2/scrape`

`base` defaults to `https://api.firecrawl.dev` and can be overridden with
`base_url` (e.g. for self-hosted Firecrawl).

## Content limits

`max_content_chars` truncates scraped content; `search_limit` caps results
per query. Referenced web content counts toward the model's context window —
use `/compact` if needed.
