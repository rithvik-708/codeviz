;; requires: com.stripe | software.amazon.awssdk | com.twilio | sendgrid | openai

; Stripe: PaymentIntent.create(params)
(method_invocation
  object: (identifier) @_s
  name: (identifier) @_n
  (#any-of? @_s "PaymentIntent" "Charge" "Customer" "Refund" "Subscription" "Session")
  (#any-of? @_n "create" "retrieve" "list" "update" "cancel" "confirm" "capture")
  (#set! requires "com.stripe")
  (#set! fact "call") (#set! protocol "sdk") (#set! target "Stripe") (#set! client "stripe-java")) @fact

; AWS SDK v2: S3Client.builder() / SqsClient.create()
(method_invocation
  object: (identifier) @detail
  name: (identifier) @_n
  (#match? @detail "^[A-Z][A-Za-z0-9]*(Async)?Client$")
  (#any-of? @_n "builder" "create")
  (#set! requires "software.amazon.awssdk")
  (#set! fact "call") (#set! protocol "sdk") (#set! target "AWS") (#set! client "aws-sdk-java")) @fact

; Twilio: Message.creator(...)
(method_invocation
  object: (identifier) @_m
  name: (identifier) @_c
  (#eq? @_m "Message")
  (#eq? @_c "creator")
  (#set! requires "com.twilio")
  (#set! fact "call") (#set! protocol "sdk") (#set! target "Twilio") (#set! client "twilio-java")) @fact
