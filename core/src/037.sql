-- The Rust upgrade rewrites owner rows and replaces existing journal triggers
-- in the same immediate transaction before advancing this marker.
PRAGMA user_version=37;
