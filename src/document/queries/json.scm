; JSON
(comment) @comment
(pair key: (string) @json.property)
((escape_sequence) @string.escape (#set! "highlight.allow-overlap"))
(string) @string
(number) @number
[(true) (false) (null)] @boolean
