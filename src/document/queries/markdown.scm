; Markdown: headings, lists and quotes
((block_quote) @quote (#set! "highlight.allow-overlap"))
(block_quote_marker) @quote.mark
((block_continuation) @quote.mark (#match? @quote.mark ">"))
(atx_heading) @title
(setext_heading (paragraph) @title)
[(setext_h1_underline) (setext_h2_underline)] @title
[(list_marker_plus) (list_marker_minus) (list_marker_star) (list_marker_dot) (list_marker_parenthesis)] @list
(link_reference_definition (link_label) @constant)
(link_reference_definition (link_destination) @link)
(link_title) @string
(backslash_escape) @string.escape
