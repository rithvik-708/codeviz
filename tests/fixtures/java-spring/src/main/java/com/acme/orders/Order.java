package com.acme.orders;

import jakarta.persistence.Entity;
import jakarta.persistence.Id;

@Entity
public class Order {
    @Id
    private Long id;
    private boolean paid;

    public Long getId() { return id; }
    public void setPaid(boolean paid) { this.paid = paid; }
}
