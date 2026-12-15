-- Bounded title fallback uses trusted pg_trgm in a separate migration-owned
-- schema. Runtime needs USAGE for read-only similarity operators; it never gets
-- CREATE or access to opentrack_extensions. Extension ownership is database-wide
-- even for isolated application schemas.
SELECT pg_advisory_xact_lock(hashtextextended('opentrack:pg_trgm:'||current_database(),0));
CREATE SCHEMA IF NOT EXISTS opentrack_trgm;
DO $extension$
DECLARE extension_owner oid; extension_schema text;
BEGIN
 IF (SELECT nspowner FROM pg_namespace WHERE nspname='opentrack_trgm')<>current_user::regrole THEN
  RAISE EXCEPTION 'The migration role must own opentrack_trgm; review namespace ownership before upgrade';
 END IF;
 SELECT e.extowner,n.nspname INTO extension_owner,extension_schema FROM pg_extension e JOIN pg_namespace n ON n.oid=e.extnamespace WHERE e.extname='pg_trgm';
 IF extension_owner IS NULL THEN
  CREATE EXTENSION pg_trgm WITH SCHEMA opentrack_trgm;
 ELSIF extension_owner<>current_user::regrole THEN
  RAISE EXCEPTION 'The migration role must own preinstalled pg_trgm; an operator must review ownership and relocate it into opentrack_trgm';
 ELSIF extension_schema<>'opentrack_trgm' THEN
  RAISE EXCEPTION 'Preinstalled pg_trgm requires database-operator relocation into migration-owned opentrack_trgm before upgrade';
 END IF;
END $extension$;
REVOKE ALL ON SCHEMA opentrack_trgm FROM PUBLIC;
-- Grant only the serving runtime role(s) USAGE, never CREATE. The runtime role
-- is the database-named role and/or a role holding SELECT on the issues table.
DO $runtime$
DECLARE runtime_role text;
BEGIN
 FOR runtime_role IN
  SELECT rolname FROM pg_roles
  WHERE rolname=current_database() AND rolname<>current_user
  UNION
  SELECT DISTINCT g.grantee FROM information_schema.role_table_grants g
  WHERE g.table_schema=current_schema() AND g.table_name='issues'
    AND g.privilege_type='SELECT' AND g.grantee<>current_user
 LOOP
  EXECUTE format('GRANT USAGE ON SCHEMA opentrack_trgm TO %I',runtime_role);
  EXECUTE format('REVOKE CREATE ON SCHEMA opentrack_trgm FROM %I',runtime_role);
 END LOOP;
END $runtime$;
CREATE INDEX issues_title_trgm ON issues USING gin(title opentrack_trgm.gin_trgm_ops) WHERE deleted_at IS NULL;
