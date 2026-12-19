;; requires: reqwest | ureq | surf

; reqwest::get(url) / ureq::post(url)
(call_expression
  function: (scoped_identifier
    path: (identifier) @client
    name: (identifier) @method)
  arguments: (arguments . (_) @target) @fact
  (#any-of? @client "reqwest" "ureq" "surf")
  (#any-of? @method "get" "post" "put" "patch" "delete" "head")
  (#set! fact "call")
  (#set! protocol "http"))

; client.get(url) / .post(format!("{}/orders", base))
(call_expression
  function: (field_expression field: (field_identifier) @method)
  arguments: (arguments . (_) @target) @fact
  (#any-of? @method "get" "post" "put" "patch" "delete" "head")
  (#set! fact "call")
  (#set! protocol "http")
  (#set! client "http client"))
