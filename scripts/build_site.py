#!/usr/bin/env python3
"""Build the ChimpChat GitHub Pages site from Markdown docs.

Generates site/docs/*.html and site/index.html is authored separately.
Run from the repository root:  python3 scripts/build_site.py
"""
import html
import os
import re

import markdown

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
SITE = os.path.join(ROOT, "site")
DOCS_OUT = os.path.join(SITE, "docs")

CSS = "/assets/style.css"

def page(title, body, nav_active=""):
    nav = [
        ("/", "Home"),
        ("/docs/getting-started.html", "Docs"),
        ("https://github.com/live-by-unix/chimpchat", "GitHub"),
        ("https://github.com/live-by-unix/chimpchat/releases", "Releases"),
    ]
    parts = []
    for href, label in nav:
        cls = ' class="active"' if label == nav_active else ""
        parts.append(f'<a href="{href}"{cls}>{label}</a>')
    nav_html = "".join(parts)
    return f"""<!DOCTYPE html>
<html lang="en">
<head>
<meta charset="utf-8">
<meta name="viewport" content="width=device-width, initial-scale=1">
<title>{html.escape(title)} — ChimpChat</title>
<meta name="description" content="ChimpChat — your terminal. Your models. Your agent. A cross-platform AI agent for your terminal.">
<link rel="icon" href="/favicon.svg" type="image/svg+xml">
<link rel="stylesheet" href="{CSS}">
</head>
<body>
<header class="site-header">
  <div class="wrap">
    <a class="brand" href="/"><span class="mark">C</span> ChimpChat</a>
    <nav>{nav_html}</nav>
  </div>
</header>
<main class="wrap docs">
{body}
</main>
<footer class="site-footer">
  <div class="wrap">
    <p>ChimpChat is licensed under the BSD 3-Clause License.
    <a href="https://github.com/live-by-unix/chimpchat">Source</a> ·
    <a href="https://github.com/live-by-unix/chimpchat/security">Security</a></p>
  </div>
</footer>
</body>
</html>
"""

# Map of (source md, output name, nav label)
PAGES = [
    ("docs/getting-started.md", "getting-started.html", "Docs"),
    ("INSTALLATION.md", "installation.html", "Docs"),
    ("CONFIGURATION.md", "configuration.html", "Docs"),
    ("docs/providers.md", "providers.html", "Docs"),
    ("docs/custom-endpoints.md", "custom-endpoints.html", "Docs"),
    ("docs/authentication.md", "authentication.html", "Docs"),
    ("docs/firecrawl.md", "firecrawl.html", "Docs"),
    ("docs/slash-commands.md", "slash-commands.html", "Docs"),
    ("docs/cli.md", "cli.html", "Docs"),
    ("docs/file-references.md", "file-references.html", "Docs"),
    ("docs/terminal-execution.md", "terminal-execution.html", "Docs"),
    ("docs/permissions.md", "permissions.html", "Docs"),
    ("docs/approval-modes.md", "approval-modes.html", "Docs"),
    ("docs/conversations.md", "conversations.html", "Docs"),
    ("docs/troubleshooting.md", "troubleshooting.html", "Docs"),
    ("docs/diagnostics.md", "diagnostics.html", "Docs"),
    ("docs/security.md", "security.html", "Docs"),
    ("ARCHITECTURE.md", "architecture.html", "Docs"),
    ("SECURITY_MODEL.md", "security-model.html", "Docs"),
    ("TESTING.md", "testing.html", "Docs"),
]

INDEX = [
    ("getting-started.html", "Getting started"),
    ("installation.html", "Installation"),
    ("configuration.html", "Configuration"),
    ("providers.html", "Providers"),
    ("custom-endpoints.html", "Custom endpoints"),
    ("authentication.html", "Authentication"),
    ("firecrawl.html", "Firecrawl"),
    ("slash-commands.html", "Slash commands"),
    ("cli.html", "CLI reference"),
    ("file-references.html", "File references"),
    ("terminal-execution.html", "Terminal execution"),
    ("permissions.html", "Permissions"),
    ("approval-modes.html", "Auto & bypass modes"),
    ("conversations.html", "Conversations"),
    ("troubleshooting.html", "Troubleshooting"),
    ("diagnostics.html", "Diagnostics"),
    ("security.html", "Security"),
    ("architecture.html", "Architecture"),
    ("security-model.html", "Security model"),
    ("testing.html", "Testing"),
]

def md_to_html(text):
    # Rewrite relative .md links to .html
    def fix(m):
        href = m.group(1)
        if href.endswith(".md"):
            href = href[:-3] + ".html"
            # All generated pages live in site/docs/; normalize paths.
            href = href.removeprefix("../").removeprefix("docs/")
        # Normalize doc filenames to lowercase-hyphen (e.g. SECURITY_MODEL.md
        # -> security-model.html).
        base = href.rsplit("/", 1)[-1]
        norm = base.lower().replace("_", "-")
        href = href[: len(href) - len(base)] + norm
        return f']({href})'
    text = re.sub(r'\]\(([^)]+\.md)\)', fix, text)
    text = re.sub(r'\]\(([^)]+)\.md\)', fix, text)
    return markdown.markdown(text, extensions=["fenced_code", "tables", "toc"])

def main():
    os.makedirs(DOCS_OUT, exist_ok=True)
    # Docs index page listing all guides.
    items = "".join(f'<li><a href="{href}">{label}</a></li>' for href, label in INDEX)
    body = f"""
<h1>Documentation</h1>
<p>Everything you need to install, configure, and operate ChimpChat.</p>
<ul class="doc-index">{items}</ul>
"""
    with open(os.path.join(DOCS_OUT, "index.html"), "w") as f:
        f.write(page("Documentation", body, "Docs"))

    for src, out_name, _ in PAGES:
        path = os.path.join(ROOT, src)
        if not os.path.exists(path):
            print("missing:", src)
            continue
        with open(path) as f:
            text = f.read()
        title = text.split("\n", 1)[0].lstrip("# ").strip()
        body = md_to_html(text)
        with open(os.path.join(DOCS_OUT, out_name), "w") as f:
            f.write(page(title, body, "Docs"))
        print("wrote", out_name)

if __name__ == "__main__":
    main()
