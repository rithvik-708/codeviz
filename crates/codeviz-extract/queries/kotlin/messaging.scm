;; requires: KafkaTemplate | KafkaListener | RabbitTemplate | RabbitListener

; kafkaTemplate.send("orders.created", order)
(call_expression
  (navigation_expression
    (navigation_suffix (simple_identifier) @_s))
  (call_suffix (value_arguments . (value_argument . (string_literal) @topic)))
  (#eq? @_s "send")
  (#set! requires "KafkaTemplate")
  (#set! fact "message")
  (#set! system "Kafka")
  (#set! direction "produce")) @fact

; @KafkaListener(topics = ["payments"])
(annotation
  (constructor_invocation
    (user_type (type_identifier) @_l)
    (value_arguments
      (value_argument . (simple_identifier) @_k . (_) @topic)))
  (#eq? @_l "KafkaListener")
  (#eq? @_k "topics")
  (#set! fact "message")
  (#set! system "Kafka")
  (#set! direction "consume")) @fact

; rabbitTemplate.convertAndSend("exchange", "routing.key", msg)
(call_expression
  (navigation_expression
    (navigation_suffix (simple_identifier) @_s))
  (call_suffix (value_arguments . (value_argument . (string_literal)) . (value_argument . (string_literal) @topic)))
  (#eq? @_s "convertAndSend")
  (#set! requires "RabbitTemplate")
  (#set! fact "message")
  (#set! system "RabbitMQ")
  (#set! direction "produce")) @fact

; @RabbitListener(queues = ["emails"])
(annotation
  (constructor_invocation
    (user_type (type_identifier) @_l)
    (value_arguments
      (value_argument . (simple_identifier) @_k . (_) @topic)))
  (#eq? @_l "RabbitListener")
  (#eq? @_k "queues")
  (#set! fact "message")
  (#set! system "RabbitMQ")
  (#set! direction "consume")) @fact
