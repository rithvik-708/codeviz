;; requires: aws-sdk-go | stripe-go | openai-go | go-openai | sendgrid-go | twilio-go

; AWS: s3.NewFromConfig(cfg) / sqs.NewFromConfig(cfg)
(call_expression
  function: (selector_expression
    operand: (identifier) @detail
    field: (field_identifier) @_n)
  (#eq? @_n "NewFromConfig")
  (#set! requires "aws-sdk-go")
  (#set! fact "call") (#set! protocol "sdk") (#set! target "AWS") (#set! client "aws-sdk-go")) @fact

; Stripe: paymentintent.New(params) / stripe.Key = ...
(call_expression
  function: (selector_expression
    operand: (identifier) @_s
    field: (field_identifier) @_n)
  (#any-of? @_s "paymentintent" "charge" "customer" "checkout" "session" "refund" "subscription" "invoice")
  (#any-of? @_n "New" "Get" "Update" "Cancel" "Confirm" "Capture" "List")
  (#set! requires "stripe-go")
  (#set! fact "call") (#set! protocol "sdk") (#set! target "Stripe") (#set! client "stripe-go")) @fact

; OpenAI: openai.NewClient(...)
(call_expression
  function: (selector_expression
    operand: (identifier) @_o
    field: (field_identifier) @_n)
  (#eq? @_o "openai")
  (#eq? @_n "NewClient")
  (#set! fact "call") (#set! protocol "sdk") (#set! target "OpenAI") (#set! client "openai-go")) @fact

; SendGrid / Twilio
(call_expression
  function: (selector_expression
    operand: (identifier) @_o
    field: (field_identifier) @_n)
  (#eq? @_o "sendgrid")
  (#eq? @_n "NewSendClient")
  (#set! fact "call") (#set! protocol "sdk") (#set! target "SendGrid") (#set! client "sendgrid-go")) @fact

(call_expression
  function: (selector_expression
    operand: (identifier) @_o
    field: (field_identifier) @_n)
  (#eq? @_o "twilio")
  (#any-of? @_n "NewRestClient" "NewRestClientWithParams")
  (#set! fact "call") (#set! protocol "sdk") (#set! target "Twilio") (#set! client "twilio-go")) @fact
