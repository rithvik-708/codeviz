;; requires: Repository | JdbcTemplate | EntityManager | RedisTemplate | MongoTemplate | jdbc

; interface OrderRepository extends JpaRepository<Order, Long>
(interface_declaration
  (extends_interfaces
    (type_list
      (generic_type
        (type_identifier) @_r
        (type_arguments . (type_identifier) @entity))))
  (#any-of? @_r "JpaRepository" "CrudRepository" "PagingAndSortingRepository" "ListCrudRepository" "JpaSpecificationExecutor")
  (#set! fact "data")
  (#set! store "JPA")
  (#set! op "use")) @fact

(interface_declaration
  (extends_interfaces
    (type_list
      (generic_type
        (type_identifier) @_r
        (type_arguments . (type_identifier) @entity))))
  (#any-of? @_r "MongoRepository" "ReactiveMongoRepository")
  (#set! fact "data")
  (#set! store "MongoDB")
  (#set! op "use")) @fact

; orderRepository.save(order) / repo.findById(id)
(method_invocation
  object: (identifier) @_o
  name: (identifier) @op
  (#match? @_o "([Rr]epo|Repository)$")
  (#match? @op "^(save|saveAll|saveAndFlush|find|findAll|findBy|findById|getReferenceById|delete|deleteById|deleteAll|count|exists|existsById)")
  (#set! fact "data")
  (#set! store "Spring Data")) @fact

(method_invocation
  object: (field_access field: (identifier) @_o)
  name: (identifier) @op
  (#match? @_o "([Rr]epo|Repository)$")
  (#match? @op "^(save|saveAll|saveAndFlush|find|findAll|findBy|findById|getReferenceById|delete|deleteById|deleteAll|count|exists|existsById)")
  (#set! fact "data")
  (#set! store "Spring Data")) @fact

; jdbcTemplate.query("SELECT ...", ...) / update("INSERT ...")
(method_invocation
  name: (identifier) @_q
  arguments: (argument_list . (_) @sql)
  (#any-of? @_q "query" "queryForObject" "queryForList" "queryForMap" "update" "batchUpdate" "execute" "createQuery" "createNativeQuery" "prepareStatement" "executeQuery" "executeUpdate")
  (#set! fact "data")) @fact

; redisTemplate.opsForValue()
(method_invocation
  name: (identifier) @_o
  (#match? @_o "^opsFor")
  (#set! requires "RedisTemplate")
  (#set! fact "data")
  (#set! store "Redis")
  (#set! op "use")) @fact

; mongoTemplate.find(query, Order.class)
(method_invocation
  object: (identifier) @_m
  name: (identifier) @op
  arguments: (argument_list (class_literal (type_identifier) @entity))
  (#match? @_m "[Mm]ongoTemplate$")
  (#set! fact "data")
  (#set! store "MongoDB")) @fact
