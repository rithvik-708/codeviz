;; framework: gRPC
;; requires: google.golang.org/grpc

; pb.RegisterOrdersServer(s, &server{}): the service this unit serves.
(call_expression
  function: [(identifier) @name
             (selector_expression field: (field_identifier) @name)]
  (#match? @name "^Register[A-Za-z0-9_]+Server$")
  (#set! fact "route")
  (#set! method "RPC")
  (#set! path_from "grpc-register")) @fact

; grpc.Dial("inventory:50051", ...) / grpc.NewClient("inventory:50051")
(call_expression
  function: (selector_expression
    operand: (identifier) @_g
    field: (field_identifier) @_d)
  arguments: (argument_list . (_) @target)
  (#eq? @_g "grpc")
  (#any-of? @_d "Dial" "DialContext" "NewClient")
  (#set! fact "call")
  (#set! protocol "grpc")
  (#set! client "grpc-go")) @fact
