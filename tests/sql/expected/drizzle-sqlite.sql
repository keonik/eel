CREATE TABLE `authors` (
	`id` integer PRIMARY KEY NOT NULL,
	`email` text NOT NULL,
	`name` text,
	`mentor_id` integer,
	FOREIGN KEY (`mentor_id`) REFERENCES `authors`(`id`) ON UPDATE no action ON DELETE no action
);

CREATE UNIQUE INDEX `authors_email_unique` ON `authors` (`email`);
CREATE TABLE `post_tags` (
	`post_id` integer NOT NULL,
	`tag_id` integer NOT NULL,
	PRIMARY KEY(`post_id`, `tag_id`),
	FOREIGN KEY (`post_id`) REFERENCES `posts`(`id`) ON UPDATE no action ON DELETE no action,
	FOREIGN KEY (`tag_id`) REFERENCES `tags`(`id`) ON UPDATE no action ON DELETE no action
);

CREATE TABLE `posts` (
	`id` integer PRIMARY KEY NOT NULL,
	`author_id` integer NOT NULL,
	`title` text,
	`status` text DEFAULT 'draft' NOT NULL,
	FOREIGN KEY (`author_id`) REFERENCES `authors`(`id`) ON UPDATE no action ON DELETE cascade
);

CREATE INDEX `posts_author_idx` ON `posts` (`author_id`);
CREATE TABLE `profiles` (
	`id` integer PRIMARY KEY NOT NULL,
	`author_id` integer NOT NULL,
	`bio` text,
	FOREIGN KEY (`author_id`) REFERENCES `authors`(`id`) ON UPDATE no action ON DELETE no action
);

CREATE UNIQUE INDEX `profiles_author_idx` ON `profiles` (`author_id`);
CREATE TABLE `tags` (
	`id` integer PRIMARY KEY NOT NULL,
	`label` text NOT NULL
);

CREATE UNIQUE INDEX `tags_label_unique` ON `tags` (`label`);
