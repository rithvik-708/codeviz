;; requires: requests | httpx | aiohttp

; requests.get(url) / httpx.post(url)
(call
  function: (attribute
    object: (identifier) @client
    attribute: (identifier) @method)
  arguments: (argument_list . (_) @target)
  (#any-of? @client "requests" "httpx")
  (#any-of? @method "get" "post" "put" "patch" "delete" "head" "options")
  (#set! fact "call")
  (#set! protocol "http")) @fact

; requests.request("POST", url)
(call
  function: (attribute
    object: (identifier) @client
    attribute: (identifier) @_r)
  arguments: (argument_list . (string) @method . (_) @target)
  (#any-of? @client "requests" "httpx")
  (#eq? @_r "request")
  (#set! fact "call")
  (#set! protocol "http")) @fact

; client.get(url) / self.session.post(url) on httpx / aiohttp clients
(call
  function: (attribute
    object: [(identifier) (attribute)] @client
    attribute: (identifier) @method)
  arguments: (argument_list . [(string) (concatenated_string)] @target)
  (#match? @client "(client|session|http)$")
  (#any-of? @method "get" "post" "put" "patch" "delete")
  (#set! fact "call")
  (#set! protocol "http")) @fact
