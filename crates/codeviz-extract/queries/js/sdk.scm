; Vendor SDK clients: `new Stripe(key)`, `Stripe(key)`, ...

([(new_expression constructor: (identifier) @_c) (call_expression function: (identifier) @_c)] @fact
  (#match? @_c "^(Stripe)$")
  (#set! fact "call") (#set! protocol "sdk") (#set! target "Stripe") (#set! client "stripe"))

([(new_expression constructor: (identifier) @_c) (call_expression function: (identifier) @_c)] @fact
  (#match? @_c "^((Azure)?OpenAI)$")
  (#set! fact "call") (#set! protocol "sdk") (#set! target "OpenAI") (#set! client "openai"))

([(new_expression constructor: (identifier) @_c) (call_expression function: (identifier) @_c)] @fact
  (#match? @_c "^(Anthropic)$")
  (#set! fact "call") (#set! protocol "sdk") (#set! target "Anthropic") (#set! client "@anthropic-ai/sdk"))

([(new_expression constructor: (identifier) @_c) (call_expression function: (identifier) @_c)] @fact
  (#match? @_c "^(Resend)$")
  (#set! fact "call") (#set! protocol "sdk") (#set! target "Resend") (#set! client "resend"))

([(new_expression constructor: (identifier) @_c) (call_expression function: (identifier) @_c)] @fact
  (#match? @_c "^(Twilio|twilio)$")
  (#set! fact "call") (#set! protocol "sdk") (#set! target "Twilio") (#set! client "twilio"))

([(new_expression constructor: (identifier) @_c) (call_expression function: (identifier) @_c)] @fact
  (#match? @_c "^((S3|DynamoDB|DynamoDBDocument|SQS|SNS|SES|SESv2|Lambda|SecretsManager|Kinesis|EventBridge|CognitoIdentityProvider|Bedrock|BedrockRuntime)Client)$")
  (#set! fact "call") (#set! protocol "sdk") (#set! target "AWS") (#set! client "@aws-sdk"))

([(new_expression constructor: (identifier) @_c) (call_expression function: (identifier) @_c)] @fact
  (#match? @_c "^(GoogleGenerativeAI|GoogleGenAI)$")
  (#set! fact "call") (#set! protocol "sdk") (#set! target "Google Gemini") (#set! client "@google/genai"))

([(new_expression constructor: (identifier) @_c) (call_expression function: (identifier) @_c)] @fact
  (#match? @_c "^(Pinecone)$")
  (#set! fact "call") (#set! protocol "sdk") (#set! target "Pinecone") (#set! client "pinecone"))

([(new_expression constructor: (identifier) @_c) (call_expression function: (identifier) @_c)] @fact
  (#match? @_c "^(Octokit)$")
  (#set! fact "call") (#set! protocol "sdk") (#set! target "GitHub") (#set! client "octokit"))

([(new_expression constructor: (identifier) @_c) (call_expression function: (identifier) @_c)] @fact
  (#match? @_c "^((Async)?Groq)$")
  (#set! fact "call") (#set! protocol "sdk") (#set! target "Groq") (#set! client "groq-sdk"))

([(new_expression constructor: (identifier) @_c) (call_expression function: (identifier) @_c)] @fact
  (#match? @_c "^(Mistral)$")
  (#set! fact "call") (#set! protocol "sdk") (#set! target "Mistral AI") (#set! client "@mistralai/mistralai"))

([(new_expression constructor: (identifier) @_c) (call_expression function: (identifier) @_c)] @fact
  (#match? @_c "^(CohereClient(V2)?)$")
  (#set! fact "call") (#set! protocol "sdk") (#set! target "Cohere") (#set! client "cohere-ai"))

([(new_expression constructor: (identifier) @_c) (call_expression function: (identifier) @_c)] @fact
  (#match? @_c "^(PostHog)$")
  (#set! fact "call") (#set! protocol "sdk") (#set! target "PostHog") (#set! client "posthog"))

(call_expression
  function: (member_expression object: (identifier) @_o property: (property_identifier) @_m)
  (#eq? @_o "sgMail")
  (#match? @_m "^(send)$")
  (#set! fact "call") (#set! protocol "sdk") (#set! target "SendGrid") (#set! client "@sendgrid/mail")) @fact

(call_expression
  function: (member_expression object: (identifier) @_o property: (property_identifier) @_m)
  (#eq? @_o "Sentry")
  (#match? @_m "^(init)$")
  (#set! fact "call") (#set! protocol "sdk") (#set! target "Sentry") (#set! client "@sentry")) @fact

(call_expression
  function: (member_expression object: (identifier) @_o property: (property_identifier) @_m)
  (#eq? @_o "posthog")
  (#match? @_m "^(init|capture)$")
  (#set! fact "call") (#set! protocol "sdk") (#set! target "PostHog") (#set! client "posthog")) @fact

(call_expression
  function: (identifier) @_f
  (#eq? @_f "initializeApp")
  (#set! requires "firebase")
  (#set! fact "call") (#set! protocol "sdk") (#set! target "Firebase") (#set! client "firebase")) @fact
