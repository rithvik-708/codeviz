;; requires: sarama | segmentio/kafka-go | confluent-kafka-go | nats.go | amqp

; sarama: &sarama.ProducerMessage{Topic: "orders.created", ...}. Only literal topics:
; a helper's `topic` parameter names no topic.
(composite_literal
  type: (qualified_type
    package: (package_identifier) @_p
    name: (type_identifier) @_t)
  body: (literal_value
    (keyed_element
      key: (literal_element (identifier) @_k)
      value: (literal_element (interpreted_string_literal) @topic)))
  (#eq? @_p "sarama")
  (#eq? @_t "ProducerMessage")
  (#eq? @_k "Topic")
  (#set! fact "message")
  (#set! system "Kafka")
  (#set! direction "produce")) @fact

; sarama: consumer.ConsumePartition("orders.created", 0, offset)
(call_expression
  function: (selector_expression field: (field_identifier) @_c)
  arguments: (argument_list . (interpreted_string_literal) @topic)
  (#eq? @_c "ConsumePartition")
  (#set! fact "message")
  (#set! system "Kafka")
  (#set! direction "consume")) @fact

; sarama consumer groups: group.Consume(ctx, []string{"orders.created"}, handler)
(call_expression
  function: (selector_expression field: (field_identifier) @_c)
  arguments: (argument_list . (_) . (composite_literal body: (literal_value . (literal_element (interpreted_string_literal) @topic))))
  (#eq? @_c "Consume")
  (#set! requires "sarama")
  (#set! fact "message")
  (#set! system "Kafka")
  (#set! direction "consume")) @fact

; kafka-go: kafka.Writer{Topic: "x"} / kafka.ReaderConfig{Topic: "x"}
(composite_literal
  type: (qualified_type
    package: (package_identifier) @_p
    name: (type_identifier) @_t)
  body: (literal_value
    (keyed_element
      key: (literal_element (identifier) @_k)
      value: (literal_element (interpreted_string_literal) @topic)))
  (#eq? @_p "kafka")
  (#any-of? @_t "Writer" "WriterConfig")
  (#eq? @_k "Topic")
  (#set! fact "message")
  (#set! system "Kafka")
  (#set! direction "produce")) @fact

(composite_literal
  type: (qualified_type
    package: (package_identifier) @_p
    name: (type_identifier) @_t)
  body: (literal_value
    (keyed_element
      key: (literal_element (identifier) @_k)
      value: (literal_element (interpreted_string_literal) @topic)))
  (#eq? @_p "kafka")
  (#eq? @_t "ReaderConfig")
  (#eq? @_k "Topic")
  (#set! fact "message")
  (#set! system "Kafka")
  (#set! direction "consume")) @fact

; nats.go: nc.Publish("orders.created", data) / nc.Subscribe("orders.created", h)
(call_expression
  function: (selector_expression field: (field_identifier) @_p)
  arguments: (argument_list . (interpreted_string_literal) @topic)
  (#eq? @_p "Publish")
  (#set! requires "nats.go")
  (#set! fact "message")
  (#set! system "NATS")
  (#set! direction "produce")) @fact

(call_expression
  function: (selector_expression field: (field_identifier) @_s)
  arguments: (argument_list . (interpreted_string_literal) @topic)
  (#any-of? @_s "Subscribe" "QueueSubscribe" "ChanSubscribe")
  (#set! requires "nats.go")
  (#set! fact "message")
  (#set! system "NATS")
  (#set! direction "consume")) @fact

; amqp: ch.PublishWithContext(ctx, "exchange", "routing.key", ...) / ch.Consume("queue", ...)
(call_expression
  function: (selector_expression field: (field_identifier) @_p)
  arguments: (argument_list . (_) . (interpreted_string_literal) . (interpreted_string_literal) @topic)
  (#eq? @_p "PublishWithContext")
  (#set! requires "amqp")
  (#set! fact "message")
  (#set! system "RabbitMQ")
  (#set! direction "produce")) @fact

(call_expression
  function: (selector_expression field: (field_identifier) @_c)
  arguments: (argument_list . (interpreted_string_literal) @topic)
  (#eq? @_c "Consume")
  (#set! requires "amqp")
  (#set! fact "message")
  (#set! system "RabbitMQ")
  (#set! direction "consume")) @fact
