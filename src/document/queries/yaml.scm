; YAML
(comment) @comment

; Keys come before the values, which have the same nodes.
(block_mapping_pair key: (flow_node [(double_quote_scalar) (single_quote_scalar)] @tag))
(block_mapping_pair key: (flow_node (plain_scalar (_) @tag)))
(flow_mapping (_ key: (flow_node [(double_quote_scalar) (single_quote_scalar)] @tag)))
(flow_mapping (_ key: (flow_node (plain_scalar (_) @tag))))

[(boolean_scalar) (null_scalar)] @boolean
[(integer_scalar) (float_scalar)] @number
(timestamp_scalar) @number
(double_quote_scalar) @string
[(block_scalar) (single_quote_scalar) (string_scalar)] @string.attribute
((escape_sequence) @string.escape (#set! "highlight.allow-overlap"))

[(anchor_name) (alias_name)] @variable
["&" "*"] @keyword.control
(tag) @storage
[(yaml_directive) (tag_directive) (reserved_directive)] @keyword.control
["|" ">"] @keyword.control
