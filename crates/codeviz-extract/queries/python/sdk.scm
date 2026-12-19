; Vendor SDK clients and calls. One pattern per vendor; `target` names the service.

((call function: [(identifier) (attribute)] @_f) @fact
  (#match? @_f "^(openai\\.|(Async)?(Azure)?OpenAI$)")
  (#set! fact "call") (#set! protocol "sdk") (#set! target "OpenAI") (#set! client "openai"))

((call function: [(identifier) (attribute)] @_f) @fact
  (#match? @_f "^(anthropic\\.|(Async)?Anthropic(Bedrock|Vertex)?$)")
  (#set! fact "call") (#set! protocol "sdk") (#set! target "Anthropic") (#set! client "anthropic"))

((call function: (attribute) @_f) @fact
  (#match? @_f "^stripe\\.")
  (#set! fact "call") (#set! protocol "sdk") (#set! target "Stripe") (#set! client "stripe"))

((call function: (attribute) @_f) @fact
  (#match? @_f "^boto3\\.(client|resource|Session)$")
  (#set! fact "call") (#set! protocol "sdk") (#set! target "AWS") (#set! client "boto3"))

((call function: [(identifier) (attribute)] @_f) @fact
  (#match? @_f "SendGridAPIClient$")
  (#set! fact "call") (#set! protocol "sdk") (#set! target "SendGrid") (#set! client "sendgrid"))

((call function: (attribute) @_f) @fact
  (#match? @_f "^genai\\.(Client|GenerativeModel|configure)$")
  (#set! fact "call") (#set! protocol "sdk") (#set! target "Google Gemini") (#set! client "google-genai"))

((call function: (attribute) @_f) @fact
  (#match? @_f "^resend\\.")
  (#set! fact "call") (#set! protocol "sdk") (#set! target "Resend") (#set! client "resend"))

((call function: (attribute) @_f) @fact
  (#match? @_f "^sentry_sdk\\.init$")
  (#set! fact "call") (#set! protocol "sdk") (#set! target "Sentry") (#set! client "sentry_sdk"))

((call function: [(identifier) (attribute)] @_f) @fact
  (#match? @_f "^cohere\\.(Async)?Client(V2)?$")
  (#set! fact "call") (#set! protocol "sdk") (#set! target "Cohere") (#set! client "cohere"))

((call function: [(identifier) (attribute)] @_f) @fact
  (#match? @_f "^(Async)?Groq$")
  (#set! fact "call") (#set! protocol "sdk") (#set! target "Groq") (#set! client "groq"))

((call function: [(identifier) (attribute)] @_f) @fact
  (#match? @_f "^Mistral$")
  (#set! fact "call") (#set! protocol "sdk") (#set! target "Mistral AI") (#set! client "mistralai"))

((call function: [(identifier) (attribute)] @_f) @fact
  (#match? @_f "^Pinecone$")
  (#set! fact "call") (#set! protocol "sdk") (#set! target "Pinecone") (#set! client "pinecone"))

((call function: (attribute) @_f) @fact
  (#match? @_f "^firebase_admin\\.initialize_app$")
  (#set! fact "call") (#set! protocol "sdk") (#set! target "Firebase") (#set! client "firebase_admin"))
