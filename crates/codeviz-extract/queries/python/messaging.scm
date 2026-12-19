;; requires: celery | kafka | pika | nats | aio_pika | dramatiq

; Celery task definitions: @app.task / @shared_task / @app.task(bind=True)
(decorated_definition
  (decorator
    [(identifier) @_t
     (attribute attribute: (identifier) @_t)
     (call function: [(identifier) @_t (attribute attribute: (identifier) @_t)])]) @fact
  definition: (function_definition name: (identifier) @topic)
  (#any-of? @_t "task" "shared_task")
  (#set! fact "message")
  (#set! system "Celery")
  (#set! direction "consume"))

; Celery calls: send_email.delay(...) / .apply_async(...)
(call
  function: (attribute
    object: (identifier) @topic
    attribute: (identifier) @_d)
  (#any-of? @_d "delay" "apply_async")
  (#set! fact "message")
  (#set! system "Celery")
  (#set! direction "produce")) @fact

; app.send_task("tasks.send_email")
(call
  function: (attribute attribute: (identifier) @_s)
  arguments: (argument_list . (string) @topic)
  (#eq? @_s "send_task")
  (#set! fact "message")
  (#set! system "Celery")
  (#set! direction "produce")) @fact

; Kafka producers: producer.send("topic", ...) / produce("topic") / send_and_wait
(call
  function: (attribute
    object: [(identifier) (attribute)] @_p
    attribute: (identifier) @_s)
  arguments: (argument_list . (string) @topic)
  (#match? @_p "producer$")
  (#any-of? @_s "send" "send_and_wait" "produce")
  (#set! fact "message")
  (#set! system "Kafka")
  (#set! direction "produce")) @fact

; KafkaConsumer("topic") / AIOKafkaConsumer("topic")
(call
  function: (identifier) @_c
  arguments: (argument_list . (string) @topic)
  (#match? @_c "KafkaConsumer$")
  (#set! fact "message")
  (#set! system "Kafka")
  (#set! direction "consume")) @fact

; consumer.subscribe(["topic"])
(call
  function: (attribute
    object: [(identifier) (attribute)] @_c
    attribute: (identifier) @_s)
  arguments: (argument_list . (list (string) @topic))
  (#match? @_c "consumer$")
  (#eq? @_s "subscribe")
  (#set! fact "message")
  (#set! system "Kafka")
  (#set! direction "consume")) @fact

; RabbitMQ (pika): basic_publish(routing_key="q") / basic_consume(queue="q")
(call
  function: (attribute attribute: (identifier) @_b)
  arguments: (argument_list
    (keyword_argument name: (identifier) @_k value: (string) @topic))
  (#eq? @_b "basic_publish")
  (#eq? @_k "routing_key")
  (#set! fact "message")
  (#set! system "RabbitMQ")
  (#set! direction "produce")) @fact

(call
  function: (attribute attribute: (identifier) @_b)
  arguments: (argument_list
    (keyword_argument name: (identifier) @_k value: (string) @topic))
  (#eq? @_b "basic_consume")
  (#eq? @_k "queue")
  (#set! fact "message")
  (#set! system "RabbitMQ")
  (#set! direction "consume")) @fact

; NATS: nc.publish("subject") / nc.subscribe("subject")
(call
  function: (attribute
    object: [(identifier) (attribute)] @_n
    attribute: (identifier) @_p)
  arguments: (argument_list . (string) @topic)
  (#match? @_n "(nc|nats|js)$")
  (#eq? @_p "publish")
  (#set! fact "message")
  (#set! system "NATS")
  (#set! direction "produce")) @fact

(call
  function: (attribute
    object: [(identifier) (attribute)] @_n
    attribute: (identifier) @_p)
  arguments: (argument_list . (string) @topic)
  (#match? @_n "(nc|nats|js)$")
  (#eq? @_p "subscribe")
  (#set! fact "message")
  (#set! system "NATS")
  (#set! direction "consume")) @fact
