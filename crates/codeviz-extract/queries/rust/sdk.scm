; Vendor SDK clients by crate path.

((scoped_identifier) @_f @fact
  (#match? @_f "^aws_(sdk_[a-z0-9]+|config)::")
  (#set! fact "call") (#set! protocol "sdk") (#set! target "AWS") (#set! client "aws-sdk"))

((scoped_identifier) @_f @fact
  (#match? @_f "^async_openai::")
  (#set! fact "call") (#set! protocol "sdk") (#set! target "OpenAI") (#set! client "async-openai"))

((scoped_identifier) @_f @fact
  (#match? @_f "^(stripe|async_stripe)::Client")
  (#set! fact "call") (#set! protocol "sdk") (#set! target "Stripe") (#set! client "async-stripe"))
