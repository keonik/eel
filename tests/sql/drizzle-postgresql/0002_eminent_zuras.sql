ALTER TYPE "public"."status" ADD VALUE 'archived';--> statement-breakpoint
DROP TABLE "drafts" CASCADE;--> statement-breakpoint
ALTER TABLE "posts" DROP COLUMN "legacy";