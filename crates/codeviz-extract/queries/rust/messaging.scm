;; requires: rdkafka | async_nats | nats | lapin

; rdkafka: FutureRecord::to("topic") / BaseRecord::to("topic")
(call_expression
  function: (scoped_identifier
    path: (identifier) @_r
    name: (identifier) @_t)
  arguments: (arguments . (string_literal) @topic)
  (#any-of? @_r "FutureRecord" "BaseRecord")
  (#eq? @_t "to")
  (#set! fact "message")
  (#set! system "Kafka")
  (#set! direction "produce")) @fact

; rdkafka: consumer.subscribe(&["topic"])
(call_expression
  function: (field_expression field: (field_identifier) @_s)
  arguments: (arguments
    (reference_expression value: (array_expression (string_literal) @topic))) @fact
  (#eq? @_s "subscribe")
  (#set! requires "rdkafka")
  (#set! fact "message")
  (#set! system "Kafka")
  (#set! direction "consume"))

; async-nats: client.publish("subject", ...) / client.subscribe("subject")
(call_expression
  function: (field_expression field: (field_identifier) @_p)
  arguments: (arguments . (string_literal) @topic) @fact
  (#eq? @_p "publish")
  (#set! requires "nats")
  (#set! fact "message")
  (#set! system "NATS")
  (#set! direction "produce"))

(call_expression
  function: (field_expression field: (field_identifier) @_p)
  arguments: (arguments . (string_literal) @topic) @fact
  (#eq? @_p "subscribe")
  (#set! requires "nats")
  (#set! fact "message")
  (#set! system "NATS")
  (#set! direction "consume"))

; lapin: basic_publish("exchange", "routing_key", ...) / basic_consume("queue", ...)
(call_expression
  function: (field_expression field: (field_identifier) @_p)
  arguments: (arguments . (string_literal) . (string_literal) @topic) @fact
  (#eq? @_p "basic_publish")
  (#set! fact "message")
  (#set! system "RabbitMQ")
  (#set! direction "produce"))

(call_expression
  function: (field_expression field: (field_identifier) @_p)
  arguments: (arguments . (string_literal) @topic) @fact
  (#eq? @_p "basic_consume")
  (#set! fact "message")
  (#set! system "RabbitMQ")
  (#set! direction "consume"))
