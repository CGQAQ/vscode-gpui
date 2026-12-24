(fenced_code_block
  (info_string (language) @injection.language)
  (code_fence_content) @injection.content)
((html_block) @injection.content (#set! injection.language "html"))
((minus_metadata) @injection.content (#set! injection.language "yaml"))
((plus_metadata) @injection.content (#set! injection.language "toml"))
; A layer for each paragraph, so that a star or a quote mark between two of
; them doesn't start an emphasis.
((inline) @injection.content
  (#match? @injection.content "[*_`\\[<\\\\&]")
  (#set! injection.language "markdown-inline"))
