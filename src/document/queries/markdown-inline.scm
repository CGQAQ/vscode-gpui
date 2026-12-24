; Markdown: what is inside a paragraph
(latex_block) @block
(code_span) @raw
((emphasis) @emphasis (#set! "highlight.allow-overlap"))
((strong_emphasis) @emphasis.strong (#set! "highlight.allow-overlap"))
[(link_destination) (uri_autolink) (email_autolink)] @link
[(link_text) (image_description) (link_title)] @string
(backslash_escape) @string.escape
[(entity_reference) (numeric_character_reference)] @boolean
(html_tag) @tag
