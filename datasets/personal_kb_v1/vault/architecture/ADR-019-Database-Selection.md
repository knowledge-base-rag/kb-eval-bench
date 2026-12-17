---
id: ADR-019
status: active
effective_date: 2026-07-03
owner: Maya Patel
tags: [architecture, database, postgres]
---
# ADR-019: Control-Plane Database Selection

## Context
We evaluated PostgreSQL 17, MongoDB 8, and CockroachDB for the multi-tenant control plane.

## Decision
We **explicitly rejected MongoDB** due to missing native row-level security (RLS) policies and weaker transactional audit guarantees.
Helios Meridian remains strictly on **PostgreSQL 17** with `FORCE ROW LEVEL SECURITY` enabled on all tenant tables and `NOBYPASSRLS` application roles.

## Operational Limits
- Maximum connection pool per API pod: 32 connections.
- Statement timeout for interactive queries: 4,500 ms.
- Point-in-time recovery (PITR) WAL retention window: 14 days.
