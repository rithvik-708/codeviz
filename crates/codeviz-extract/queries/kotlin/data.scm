;; requires: Repository | JdbcTemplate | RedisTemplate | MongoTemplate | exposed

; interface OrderRepository : JpaRepository<Order, Long>
(class_declaration
  (delegation_specifier
    (user_type
      (type_identifier) @_r
      (type_arguments . (type_projection (user_type (type_identifier) @entity)))))
  (#any-of? @_r "JpaRepository" "CrudRepository" "PagingAndSortingRepository" "ListCrudRepository" "CoroutineCrudRepository")
  (#set! fact "data")
  (#set! store "JPA")
  (#set! op "use")) @fact

(class_declaration
  (delegation_specifier
    (user_type
      (type_identifier) @_r
      (type_arguments . (type_projection (user_type (type_identifier) @entity)))))
  (#any-of? @_r "MongoRepository" "ReactiveMongoRepository" "CoroutineMongoRepository")
  (#set! fact "data")
  (#set! store "MongoDB")
  (#set! op "use")) @fact

; orderRepository.save(order) / repo.findById(id)
(call_expression
  (navigation_expression
    (simple_identifier) @_o
    (navigation_suffix (simple_identifier) @op))
  (#match? @_o "([Rr]epo|Repository)$")
  (#match? @op "^(save|saveAll|saveAndFlush|find|findAll|findBy|findById|getReferenceById|delete|deleteById|deleteAll|count|exists|existsById)")
  (#set! fact "data")
  (#set! store "Spring Data")) @fact

; jdbcTemplate.query("SELECT ...") / update("INSERT ...")
(call_expression
  (navigation_expression
    (navigation_suffix (simple_identifier) @_q))
  (call_suffix (value_arguments . (value_argument . (string_literal) @sql)))
  (#any-of? @_q "query" "queryForObject" "queryForList" "queryForMap" "update" "batchUpdate" "execute" "createQuery" "createNativeQuery" "exec")
  (#set! fact "data")) @fact

; redisTemplate.opsForValue()
(call_expression
  (navigation_expression
    (navigation_suffix (simple_identifier) @_o))
  (#match? @_o "^opsFor")
  (#set! requires "RedisTemplate")
  (#set! fact "data")
  (#set! store "Redis")
  (#set! op "use")) @fact
