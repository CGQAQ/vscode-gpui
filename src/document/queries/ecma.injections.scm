; Texts such as css`…` name their language in front of them. The component also
; looks for JSDoc, regular expressions, SQL and GraphQL, but has no grammar for them.
((_
  function: (identifier) @injection.language
  arguments: (_ (string_fragment) @injection.content))
  (#match? @injection.language "^(css|js|json|ts|ya?ml)$"))
((_
  function: (identifier) @_name
  arguments: (template_string) @injection.content)
  (#eq? @_name "html")
  (#set! injection.language "html"))
