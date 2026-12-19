;; requires: net/http | go-resty

; http.Get(url) / http.Post(url, ...)
(call_expression
  function: (selector_expression
    operand: (identifier) @_h
    field: (field_identifier) @method)
  arguments: (argument_list . (_) @target)
  (#eq? @_h "http")
  (#any-of? @method "Get" "Post" "Head" "PostForm")
  (#set! fact "call")
  (#set! protocol "http")
  (#set! client "net/http")) @fact

; http.NewRequest("POST", url, body)
(call_expression
  function: (selector_expression
    operand: (identifier) @_h
    field: (field_identifier) @_n)
  arguments: (argument_list . (_) @method . (_) @target)
  (#eq? @_h "http")
  (#eq? @_n "NewRequest")
  (#set! fact "call")
  (#set! protocol "http")
  (#set! client "net/http")) @fact

; http.NewRequestWithContext(ctx, "POST", url, body)
(call_expression
  function: (selector_expression
    operand: (identifier) @_h
    field: (field_identifier) @_n)
  arguments: (argument_list . (_) . (_) @method . (_) @target)
  (#eq? @_h "http")
  (#eq? @_n "NewRequestWithContext")
  (#set! fact "call")
  (#set! protocol "http")
  (#set! client "net/http")) @fact

; resty: client.R().Get(url)
(call_expression
  function: (selector_expression
    operand: (call_expression function: (selector_expression field: (field_identifier) @_r))
    field: (field_identifier) @method)
  arguments: (argument_list . (_) @target)
  (#eq? @_r "R")
  (#any-of? @method "Get" "Post" "Put" "Patch" "Delete" "Head")
  (#set! requires "go-resty")
  (#set! fact "call")
  (#set! protocol "http")
  (#set! client "resty")) @fact
