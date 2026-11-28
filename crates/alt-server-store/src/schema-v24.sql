-- The live segments of a repository are read in the order of their sequences,
-- and a delta is made of what the segments before its own hold: no two live
-- segments of a repository have one sequence. The migration step that goes with
-- this version gives each a sequence of its own first, where an older version
-- left two at one. A segment that was merged away has the sequence the merged
-- one took until it is removed, so only the live ones are held to this.
DROP INDEX alt_pack_segments_live;
CREATE UNIQUE INDEX alt_pack_segments_live ON alt_pack_segments(repository, sequence) WHERE state='live';
