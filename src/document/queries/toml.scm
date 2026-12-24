; TOML
(comment) @comment
(string) @string
((escape_sequence) @string.escape (#set! "highlight.allow-overlap"))
[(integer) (float)] @number
[(offset_date_time) (local_date_time) (local_date) (local_time)] @number
(boolean) @boolean
(table [(bare_key) (quoted_key) (dotted_key)] @type)
(table_array_element [(bare_key) (quoted_key) (dotted_key)] @type)
(pair [(bare_key) (quoted_key) (dotted_key)] @css.property)
"=" @operator
