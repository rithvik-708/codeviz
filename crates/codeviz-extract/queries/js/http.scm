; Outbound HTTP. Targets must look like a URL or a path, so cache keys and
; map lookups never count.

; fetch(url, { method: "POST" })
(call_expression
  function: (identifier) @client
  arguments: (arguments . (_) @target)
  (#eq? @client "fetch")
  (#set! fact "call")
  (#set! protocol "http")) @fact

; axios.get(url) / api.post(url, body) / ky.get / got.post
(call_expression
  function: (member_expression
    object: (identifier) @client
    property: (property_identifier) @method)
  arguments: (arguments . (_) @target)
  (#match? @client "^(axios|ky|got|superagent|api|apiClient|client|http|httpClient|instance|axiosInstance|request|\\$http)$")
  (#any-of? @method "get" "post" "put" "patch" "delete" "head")
  (#set! fact "call")
  (#set! protocol "http")) @fact

; this.http.get(url) (Angular) / this.httpService.post(url) (Nest)
(call_expression
  function: (member_expression
    object: (member_expression
      object: (this)
      property: (property_identifier) @client)
    property: (property_identifier) @method)
  arguments: (arguments . (_) @target)
  (#match? @client "^(http|httpService|httpClient|api|client|axios)$")
  (#any-of? @method "get" "post" "put" "patch" "delete" "head")
  (#set! fact "call")
  (#set! protocol "http")) @fact
