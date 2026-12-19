package com.acme.billing

import jakarta.persistence.Entity
import jakarta.persistence.Id
import org.springframework.data.jpa.repository.JpaRepository

@Entity
class Invoice(@Id var id: Long = 0, var orderId: String = "", var amount: Long = 0)

interface InvoiceRepository : JpaRepository<Invoice, Long>
