# SOVEREIGN OMNI SEO INTELLIGENCE & HEADER RADAR DIRECTIVE

## 1. Context & Activation Scope
Triggered when researching keywords, auditing domains/backlinks, or analyzing YouTube video algorithms.

## 2. Mandatory Behavioral Invariants
- Execute all keyword, backlink, and video intelligence natively via `/opt/floworkos/bin/flowork-omni-seo <target> [--mode keyword|domain|youtube|auto] [--json]`. Zero external SaaS or paid API dependencies.
- Multi-Engine Routing:
  - **Keyword Mode**: Query Google & YouTube suggest APIs + heuristic search volume, CPC, keyword difficulty (KD), and search intent.
  - **Domain & Backlink Mode**: Analyze live on-page HTML (`<title>`, `<meta>`, `<h1>`), crawl link graph (DoFollow vs NoFollow ratio), query open RDAP Whois (`https://rdap.org/domain/`), and Certificate Transparency subdomains (`crt.sh`).
  - **YouTube DeepScan Mode**: Scrape embedded `ytInitialPlayerResponse` directly to extract secret algorithmic tags, views, duration, monetization status, and ad breaks.
- Desktop Integration: Do not add a resident desktop SEO widget or launcher.
- Verify all engine outputs with terminal Exit Code 0.

## 3. Strict Prohibitions
- Never reintroduce Cloudflare worker dependencies or third-party paid scraping proxies.
- Never add desktop SEO entry points without an explicit user request.
- Never hardcode personal username paths in engine code.
