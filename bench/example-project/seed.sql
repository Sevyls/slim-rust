-- MySQL dump 10.13  Distrib 26.10.0, for macos27.2 (arm64)
--
-- Host: 127.0.0.1    Database: slim_example_project
-- ------------------------------------------------------
-- Server version	26.10.0

/*!40101 SET @OLD_CHARACTER_SET_CLIENT=@@CHARACTER_SET_CLIENT */;
/*!40101 SET @OLD_CHARACTER_SET_RESULTS=@@CHARACTER_SET_RESULTS */;
/*!40101 SET @OLD_COLLATION_CONNECTION=@@COLLATION_CONNECTION */;
/*!50503 SET NAMES utf8mb4 */;
/*!40103 SET @OLD_TIME_ZONE=@@TIME_ZONE */;
/*!40103 SET TIME_ZONE='+00:00' */;
/*!40014 SET @OLD_UNIQUE_CHECKS=@@UNIQUE_CHECKS, UNIQUE_CHECKS=0 */;
/*!40014 SET @OLD_FOREIGN_KEY_CHECKS=@@FOREIGN_KEY_CHECKS, FOREIGN_KEY_CHECKS=0 */;
/*!40101 SET @OLD_SQL_MODE=@@SQL_MODE, SQL_MODE='NO_AUTO_VALUE_ON_ZERO' */;
/*!40111 SET @OLD_SQL_NOTES=@@SQL_NOTES, SQL_NOTES=0 */;

--
-- Table structure for table `authentication_log`
--

DROP TABLE IF EXISTS `authentication_log`;
/*!40101 SET @saved_cs_client     = @@character_set_client */;
/*!50503 SET character_set_client = utf8mb4 */;
CREATE TABLE `authentication_log` (
  `id` int NOT NULL AUTO_INCREMENT,
  `user_id` int DEFAULT NULL,
  `email` varchar(254) CHARACTER SET utf8mb4 COLLATE utf8mb4_general_ci DEFAULT NULL,
  `ip_address` varchar(45) CHARACTER SET utf8mb4 COLLATE utf8mb4_general_ci DEFAULT NULL,
  `is_success` tinyint DEFAULT NULL,
  `created_at` datetime DEFAULT CURRENT_TIMESTAMP,
  PRIMARY KEY (`id`),
  KEY `authentication_log_user_id_fk` (`user_id`)
) ENGINE=InnoDB DEFAULT CHARSET=utf8mb4 COLLATE=utf8mb4_general_ci ROW_FORMAT=DYNAMIC;
/*!40101 SET character_set_client = @saved_cs_client */;

--
-- Dumping data for table `authentication_log`
--

LOCK TABLES `authentication_log` WRITE;
/*!40000 ALTER TABLE `authentication_log` DISABLE KEYS */;
/*!40000 ALTER TABLE `authentication_log` ENABLE KEYS */;
UNLOCK TABLES;

--
-- Table structure for table `client`
--

DROP TABLE IF EXISTS `client`;
/*!40101 SET @saved_cs_client     = @@character_set_client */;
/*!50503 SET character_set_client = utf8mb4 */;
CREATE TABLE `client` (
  `id` int NOT NULL AUTO_INCREMENT,
  `first_name` varchar(100) CHARACTER SET utf8mb4 COLLATE utf8mb4_unicode_ci DEFAULT NULL,
  `last_name` varchar(100) CHARACTER SET utf8mb4 COLLATE utf8mb4_unicode_ci DEFAULT NULL,
  `birthdate` date DEFAULT NULL,
  `location` varchar(100) CHARACTER SET utf8mb4 COLLATE utf8mb4_unicode_ci DEFAULT NULL,
  `phone` varchar(20) CHARACTER SET utf8mb4 COLLATE utf8mb4_unicode_ci DEFAULT NULL,
  `email` varchar(254) CHARACTER SET utf8mb4 COLLATE utf8mb4_unicode_ci DEFAULT NULL,
  `sex` enum('M','F','O') COLLATE utf8mb4_unicode_ci DEFAULT NULL,
  `client_message` varchar(1000) CHARACTER SET utf8mb4 COLLATE utf8mb4_unicode_ci DEFAULT NULL COMMENT 'Message that client submitted via webform',
  `vigilance_level` enum('low','medium','high') COLLATE utf8mb4_unicode_ci DEFAULT NULL,
  `user_id` int DEFAULT NULL,
  `client_status_id` int DEFAULT NULL,
  `assigned_at` datetime DEFAULT NULL COMMENT 'date at which user_id was set',
  `updated_at` datetime DEFAULT NULL ON UPDATE CURRENT_TIMESTAMP,
  `created_at` datetime NOT NULL DEFAULT CURRENT_TIMESTAMP,
  `deleted_at` datetime DEFAULT NULL,
  PRIMARY KEY (`id`),
  KEY `FK_client_user` (`user_id`),
  KEY `FK_client_status` (`client_status_id`)
) ENGINE=InnoDB AUTO_INCREMENT=11 DEFAULT CHARSET=utf8mb4 COLLATE=utf8mb4_unicode_ci ROW_FORMAT=DYNAMIC COMMENT='Advisors help and consult clients';
/*!40101 SET character_set_client = @saved_cs_client */;

--
-- Dumping data for table `client`
--

LOCK TABLES `client` WRITE;
/*!40000 ALTER TABLE `client` DISABLE KEYS */;
INSERT INTO `client` VALUES (1,'Gary','Preble','2000-02-07','Scharans','081 384 16 31','GaryHPreble@fleckens.com','M','I have been struggling with addiction to drugs for a long time and I need help to overcome it.',NULL,NULL,2,NULL,NULL,'2026-11-23 11:48:33',NULL),(2,'Royce','Obanion','1967-08-16','Bussnang','071 674 25 48','RoyceLObanion@fleckens.com','M','I have been looking for a job for months now and I can\'t seem to find any stable employment. I am running out of options and I am in need of assistance to find a job.',NULL,1,1,'2026-12-01 11:48:33',NULL,'2026-11-23 11:48:33',NULL),(3,'Anita','Gonzalez','1996-01-20','Steinhaus','027 828 44 91','AnitaNGonzalez@rhyta.com','F',NULL,NULL,2,2,'2026-12-01 11:48:33',NULL,'2026-11-23 11:48:33',NULL),(4,'John','Jackson','1953-12-10','Kesswil','052 435 34 22','JohnJJackson@teleworm.com','M',NULL,NULL,3,2,'2026-12-01 11:48:33',NULL,'2026-11-23 11:48:33',NULL),(5,'Chara','Joseph','1994-10-11','Les Avants','024 474 34 63','CharaDJoseph@einrot.com','F','I am dealing with the trauma of an event that happened to me. I need help to cope with it.',NULL,4,2,'2026-12-01 11:48:33',NULL,'2026-11-23 11:48:33',NULL),(6,'Annie','Trujillo','1954-09-29','Aproz','027 879 84 92','AnniePTrujillo@rhyta.com','F',NULL,NULL,NULL,2,NULL,NULL,'2026-11-23 11:48:33',NULL),(7,'Frank','Walker','1957-11-05','St. Pelagiberg','071 385 64 44','FrankGWalker@rhyta.com','M',NULL,NULL,NULL,2,NULL,NULL,'2026-11-23 11:48:33',NULL),(8,'Kathryn','Eggers','1953-08-01','Wengliswil','026 877 92 78','KathrynJEggers@armyspy.com','F','I am struggling with intense emotions and impulsivity and need help to improve my mental well-being.',NULL,1,1,NULL,NULL,'2026-11-23 11:48:33',NULL),(9,'Estella','Escobar','1982-10-09','La Heutte','032 267 77 50','EstellaTEscobar@jourrapide.com','F','I am dealing with domestic violence and abuse. I need help to leave the situation and find a safe place to live.',NULL,3,2,NULL,NULL,'2026-11-23 11:48:33',NULL),(10,'Erin','Freeman','2000-06-09','Arnex-sur-Nyon','022 376 13 54','ErinJFreeman@teleworm.com','M','I lost a loved one recently and I am having a hard time coping with the loss.',NULL,NULL,1,NULL,NULL,'2026-12-01 11:48:33',NULL);
/*!40000 ALTER TABLE `client` ENABLE KEYS */;
UNLOCK TABLES;

--
-- Table structure for table `client_status`
--

DROP TABLE IF EXISTS `client_status`;
/*!40101 SET @saved_cs_client     = @@character_set_client */;
/*!50503 SET character_set_client = utf8mb4 */;
CREATE TABLE `client_status` (
  `id` int NOT NULL AUTO_INCREMENT,
  `name` varchar(50) CHARACTER SET utf8mb4 COLLATE utf8mb4_unicode_ci NOT NULL DEFAULT '0',
  `deleted_at` int DEFAULT NULL,
  PRIMARY KEY (`id`)
) ENGINE=InnoDB AUTO_INCREMENT=5 DEFAULT CHARSET=utf8mb4 COLLATE=utf8mb4_unicode_ci ROW_FORMAT=DYNAMIC COMMENT='Client status';
/*!40101 SET character_set_client = @saved_cs_client */;

--
-- Dumping data for table `client_status`
--

LOCK TABLES `client_status` WRITE;
/*!40000 ALTER TABLE `client_status` DISABLE KEYS */;
INSERT INTO `client_status` VALUES (1,'Action pending',NULL),(2,'Helped',NULL),(3,'In care',NULL),(4,'Cannot help',NULL);
/*!40000 ALTER TABLE `client_status` ENABLE KEYS */;
UNLOCK TABLES;

--
-- Table structure for table `email_log`
--

DROP TABLE IF EXISTS `email_log`;
/*!40101 SET @saved_cs_client     = @@character_set_client */;
/*!50503 SET character_set_client = utf8mb4 */;
CREATE TABLE `email_log` (
  `id` int NOT NULL AUTO_INCREMENT,
  `user_id` int DEFAULT NULL,
  `from_email` varchar(254) CHARACTER SET utf8mb4 COLLATE utf8mb4_general_ci DEFAULT NULL,
  `to_email` varchar(254) CHARACTER SET utf8mb4 COLLATE utf8mb4_general_ci DEFAULT NULL,
  `other_recipient` varchar(1000) CHARACTER SET utf8mb4 COLLATE utf8mb4_general_ci DEFAULT NULL,
  `subject` varchar(998) CHARACTER SET utf8mb4 COLLATE utf8mb4_general_ci DEFAULT NULL,
  `created_at` datetime DEFAULT CURRENT_TIMESTAMP,
  PRIMARY KEY (`id`),
  KEY `email_log_user_id_fk` (`user_id`)
) ENGINE=InnoDB DEFAULT CHARSET=utf8mb4 COLLATE=utf8mb4_general_ci ROW_FORMAT=DYNAMIC;
/*!40101 SET character_set_client = @saved_cs_client */;

--
-- Dumping data for table `email_log`
--

LOCK TABLES `email_log` WRITE;
/*!40000 ALTER TABLE `email_log` DISABLE KEYS */;
/*!40000 ALTER TABLE `email_log` ENABLE KEYS */;
UNLOCK TABLES;

--
-- Table structure for table `note`
--

DROP TABLE IF EXISTS `note`;
/*!40101 SET @saved_cs_client     = @@character_set_client */;
/*!50503 SET character_set_client = utf8mb4 */;
CREATE TABLE `note` (
  `id` int NOT NULL AUTO_INCREMENT,
  `user_id` int NOT NULL,
  `client_id` int NOT NULL,
  `message` varchar(1000) CHARACTER SET utf8mb3 COLLATE utf8mb3_general_ci DEFAULT NULL,
  `is_main` tinyint(1) NOT NULL DEFAULT '0' COMMENT 'Bool if it''s the client''s main note',
  `hidden` tinyint DEFAULT NULL,
  `updated_at` datetime DEFAULT NULL ON UPDATE CURRENT_TIMESTAMP,
  `created_at` datetime NOT NULL DEFAULT CURRENT_TIMESTAMP,
  `deleted_at` datetime DEFAULT NULL,
  PRIMARY KEY (`id`),
  KEY `FK__user` (`user_id`),
  KEY `FK_note_client` (`client_id`)
) ENGINE=InnoDB AUTO_INCREMENT=22 DEFAULT CHARSET=utf8mb3 ROW_FORMAT=DYNAMIC;
/*!40101 SET character_set_client = @saved_cs_client */;

--
-- Dumping data for table `note`
--

LOCK TABLES `note` WRITE;
/*!40000 ALTER TABLE `note` DISABLE KEYS */;
INSERT INTO `note` VALUES (1,2,1,'Struggling with addiction to drugs.',1,NULL,NULL,'2026-12-02 11:48:33',NULL),(2,2,1,'Spoke with Gary today about his struggles with addiction. He expressed feelings of hopelessness and a lack of motivation to seek help. Reminded him of the resources available to him, such as counseling and support groups. Encouraged him to reach out for help and to stay strong in his recovery journey. Scheduled a follow-up call for next week to check in and provide support.',0,0,NULL,'2026-11-24 11:48:33',NULL),(3,1,2,'Difficulty finding and maintaining employment',1,NULL,NULL,'2026-12-02 11:48:33',NULL),(4,1,2,'Had a call with Royce today regarding his ongoing job search. He is feeling discouraged due to a lack of job opportunities and long periods of unemployment. Discussed the importance of tailoring his resume and cover letter to specific job openings, utilizing networking opportunities, and considering alternative job options. Provided resources such as job search websites, workshops, and career counseling services. Scheduled a follow-up call in two weeks to discuss progress and provide further support.',0,0,NULL,'2026-11-24 11:48:33',NULL),(5,1,2,'Follow-up call with Royce today to check in on his job search progress. Discussed any new job leads and any challenges he has encountered. Provided additional resources such as job fairs, and suggested to focus on online presence on LinkedIn and other professional networks. Encouraged him to not get discouraged and to keep pushing on the job search. Scheduled another follow-up call in two weeks to continue providing support and guidance.',0,0,NULL,'2026-11-24 11:48:33',NULL),(6,1,2,'Royce has called again and happily announced that he has signed a contract for a great job with lots of opportunities.',0,0,NULL,'2026-12-02 11:48:33',NULL),(7,2,3,'Anita is a single mother of two children. She is struggling to make ends meet and is behind on rent and utility payments. She is afraid she will lose her home.',1,NULL,NULL,'2026-12-02 11:48:33',NULL),(8,2,3,'Had a call with Anita today regarding her financial situation. She is behind on rent and utility payments and is afraid she will lose her home. Discussed the importance of budgeting and managing her finances. Provided resources such as financial counseling services, food banks, and utility assistance programs. Scheduled a follow-up call in a week to discuss progress and provide further support.',0,0,NULL,'2026-12-01 11:48:33',NULL),(9,3,4,'John is a veteran who is dealing with PTSD. He is experiencing flashbacks, nightmares, and is having a hard time moving on.',1,NULL,NULL,'2026-12-02 11:48:33',NULL),(10,3,4,'Had a call with John today regarding his PTSD. Discussed the importance of seeking professional help, such as therapy and counseling, to address these symptoms. Provided resources such as VA facilities and veterans support groups. Reminded them of the benefits available to them as a veteran and encouraged them to utilize these resources to aid in his recovery. Scheduled a follow-up call in two weeks to check in on his progress and provide further support.',0,0,NULL,'2026-11-24 11:48:33',NULL),(11,3,4,'Follow-up call with John today regarding his PTSD symptoms. During our conversation, he disclosed that he has been having thoughts of suicide. I expressed my concern and emphasized the importance of seeking immediate help. I provided him with the National Suicide Prevention Lifeline and encourage him to call if he is feeling suicidal. I also provided him with additional resources such as crisis hotlines and emergency services. I emphasized the importance of seeking professional help and reminded him that he is not alone in this and there are people who care about him and want to help. I scheduled another follow-up call in two days and urged him to reach out to me or the provided resources if he needs any immediate help.',0,1,NULL,'2026-12-01 11:48:33',NULL),(12,4,5,'Chara is dealing with the trauma of a past event, a car accident where she lost her loved one. She is struggling to cope with the emotional and psychological impact of the event .',1,NULL,NULL,'2026-12-02 11:48:33',NULL),(13,4,5,'Had a call with Chara today regarding her trauma. Discussed the importance of seeking professional help, such as therapy and counseling, to address these symptoms. Provided resources such as crisis hotlines and emergency services. Reminded her that she is not alone in this and there are people who care about her and want to help. Scheduled a follow-up call in two weeks to check in on her progress and provide further support.',0,0,NULL,'2026-12-01 11:48:33',NULL),(14,4,6,'Annie is struggling to find and access community resources and support for her mental health and well-being. She is experiencing difficulty navigating the complex systems and bureaucracy involved in accessing these resources. She is feeling isolated and unsupported, and is in need of assistance in finding the appropriate resources and support for her needs.',1,NULL,NULL,'2026-12-02 11:48:33',NULL),(15,4,6,'During our call today, we found a support group that was a good fit for her needs. She felt more hopeful and we scheduled a follow up call in a week.',0,0,NULL,'2026-11-24 11:48:33',NULL),(16,3,6,'Had a follow-up call with Annie today and she was very enthusiastic about the support group we found for her. She shared that the group has been a great source of support and validation for her experiences. She also mentioned that she has formed connections with other group members and it has helped her to feel less alone. I encouraged her to continue to attend the group and to make use of the resources provided by the facilitators. We scheduled another follow-up call in a month to check on her progress and to see how she is doing.',0,0,NULL,'2026-12-01 11:48:33',NULL),(17,3,7,'Frank is currently struggling with a chronic autoimmune disorder. He experiences symptoms such as pain, fatigue, and difficulty performing daily activities. He needs support to manage the illness, understand his condition, and adapt to a new normal. ',1,NULL,NULL,'2026-12-02 11:48:33',NULL),(18,3,7,'Had a call with Frank today regarding his struggles with his chronic autoimmune disorder. He expressed concerns about managing the symptoms and adjusting to the changes in his life. Discussed the importance of staying informed about his condition and actively managing it with his healthcare team. Provided information on support groups and resources such as financial assistance and home care services. Encouraged him to reach out for emotional and psychological support. Scheduled a follow-up call in two weeks to check in and provide further support.',0,0,NULL,'2026-11-24 11:48:33',NULL),(19,1,8,'I had a phone call with Kathryn today, who is seeking help with her Borderline Personality Disorder. She reported experiencing intense mood swings, difficulty maintaining stable relationships, and difficulty managing her emotions. She has a history of self-harm and has attempted suicide in the past. During the call, Kathryn expressed a willingness to seek treatment and work on managing her symptoms. I have referred her to a therapist who specializes in Borderline Personality Disorder and provided her with information on local support groups for individuals with BPD. I also discussed safety planning with her and emphasized the importance of reaching out for help during times of crisis. She me asked for a list of therapists in her region. I will email it as soon as I have it.',0,1,NULL,'2026-12-01 11:48:33',NULL),(20,3,9,'Estella is dealing with domestic violence and abuse.',1,NULL,NULL,'2026-12-02 11:48:33',NULL),(21,3,9,'I had a phone call with Estella today who expressed feeling unsafe and in need urgent help to leave the situation and find a safe place to live.\n\nDuring the call, we discussed a plan for her to leave the situation safely and confidentially . We also talked about the importance of creating a safety plan for her and her children. I advised her to pack a bag with essentials before leaving the abuser. We also discussed the importance of notifying trusted friends and family of her situation and the need to reach out to them for assistance.\n\nWe have scheduled a follow - up call for next week to check on her. I have also connected her with an advocate who specializes in domestic violence cases to provide her with emotional support and guidance throughout the process.',0,1,NULL,'2026-12-01 11:48:33',NULL);
/*!40000 ALTER TABLE `note` ENABLE KEYS */;
UNLOCK TABLES;

--
-- Table structure for table `phinx_migration_log`
--

DROP TABLE IF EXISTS `phinx_migration_log`;
/*!40101 SET @saved_cs_client     = @@character_set_client */;
/*!50503 SET character_set_client = utf8mb4 */;
CREATE TABLE `phinx_migration_log` (
  `version` bigint NOT NULL,
  `migration_name` varchar(100) COLLATE utf8mb4_unicode_ci DEFAULT NULL,
  `start_time` timestamp NULL DEFAULT NULL,
  `end_time` timestamp NULL DEFAULT NULL,
  `breakpoint` tinyint(1) NOT NULL DEFAULT '0',
  PRIMARY KEY (`version`)
) ENGINE=InnoDB DEFAULT CHARSET=utf8mb4 COLLATE=utf8mb4_unicode_ci;
/*!40101 SET character_set_client = @saved_cs_client */;

--
-- Dumping data for table `phinx_migration_log`
--

LOCK TABLES `phinx_migration_log` WRITE;
/*!40000 ALTER TABLE `phinx_migration_log` DISABLE KEYS */;
INSERT INTO `phinx_migration_log` VALUES (20240425150810,'DbChange1527712828662a71da9af9f','2026-12-02 10:48:33','2026-12-02 10:48:33',0);
/*!40000 ALTER TABLE `phinx_migration_log` ENABLE KEYS */;
UNLOCK TABLES;

--
-- Table structure for table `user`
--

DROP TABLE IF EXISTS `user`;
/*!40101 SET @saved_cs_client     = @@character_set_client */;
/*!50503 SET character_set_client = utf8mb4 */;
CREATE TABLE `user` (
  `id` int NOT NULL AUTO_INCREMENT,
  `first_name` varchar(100) CHARACTER SET utf8mb4 COLLATE utf8mb4_unicode_ci DEFAULT NULL,
  `last_name` varchar(100) CHARACTER SET utf8mb4 COLLATE utf8mb4_unicode_ci DEFAULT NULL,
  `user_role_id` int NOT NULL DEFAULT '0',
  `status` enum('active','locked','unverified','suspended') COLLATE utf8mb4_unicode_ci DEFAULT 'unverified',
  `email` varchar(254) CHARACTER SET utf8mb4 COLLATE utf8mb4_unicode_ci NOT NULL,
  `password_hash` varchar(300) CHARACTER SET utf8mb4 COLLATE utf8mb4_unicode_ci NOT NULL,
  `theme` enum('light','dark') COLLATE utf8mb4_unicode_ci DEFAULT 'light',
  `language` enum('en_US','de_CH','fr_CH') COLLATE utf8mb4_unicode_ci DEFAULT 'en_US',
  `updated_at` datetime DEFAULT NULL ON UPDATE CURRENT_TIMESTAMP,
  `created_at` datetime DEFAULT CURRENT_TIMESTAMP,
  `deleted_at` datetime DEFAULT NULL,
  PRIMARY KEY (`id`),
  KEY `FK_user_user_role` (`user_role_id`)
) ENGINE=InnoDB AUTO_INCREMENT=5 DEFAULT CHARSET=utf8mb4 COLLATE=utf8mb4_unicode_ci ROW_FORMAT=DYNAMIC;
/*!40101 SET character_set_client = @saved_cs_client */;

--
-- Dumping data for table `user`
--

LOCK TABLES `user` WRITE;
/*!40000 ALTER TABLE `user` DISABLE KEYS */;
INSERT INTO `user` VALUES (1,'Admin','Admin',1,'active','admin@user.com','$2y$10$bHOxtOEs/vBsVnzDLqP3oexZp2yi9aO.DvIloFo0/UZAksMn.VBKm','light','en_US',NULL,'2026-12-02 11:48:33',NULL),(2,'Managing-advisor','Last name',2,'active','managing-advisor@user.com','$2y$10$bHOxtOEs/vBsVnzDLqP3oexZp2yi9aO.DvIloFo0/UZAksMn.VBKm','light','en_US',NULL,'2026-12-02 11:48:33',NULL),(3,'Advisor','Surname',3,'active','advisor@user.com','$2y$10$bHOxtOEs/vBsVnzDLqP3oexZp2yi9aO.DvIloFo0/UZAksMn.VBKm','light','de_CH',NULL,'2026-12-02 11:48:33',NULL),(4,'Newcomer','Surname',4,'active','newcomer@user.com','$2y$10$bHOxtOEs/vBsVnzDLqP3oexZp2yi9aO.DvIloFo0/UZAksMn.VBKm','light','fr_CH',NULL,'2026-12-02 11:48:33',NULL);
/*!40000 ALTER TABLE `user` ENABLE KEYS */;
UNLOCK TABLES;

--
-- Table structure for table `user_activity`
--

DROP TABLE IF EXISTS `user_activity`;
/*!40101 SET @saved_cs_client     = @@character_set_client */;
/*!50503 SET character_set_client = utf8mb4 */;
CREATE TABLE `user_activity` (
  `id` int NOT NULL AUTO_INCREMENT,
  `user_id` int DEFAULT NULL,
  `action` enum('created','updated','deleted','read') COLLATE utf8mb4_unicode_ci NOT NULL,
  `table` varchar(100) CHARACTER SET utf8mb4 COLLATE utf8mb4_unicode_ci DEFAULT NULL,
  `row_id` int DEFAULT NULL,
  `data` text CHARACTER SET utf8mb4 COLLATE utf8mb4_unicode_ci,
  `datetime` datetime NOT NULL DEFAULT CURRENT_TIMESTAMP,
  `ip_address` varchar(50) CHARACTER SET utf8mb4 COLLATE utf8mb4_unicode_ci DEFAULT NULL,
  `user_agent` varchar(255) CHARACTER SET utf8mb4 COLLATE utf8mb4_unicode_ci DEFAULT NULL,
  PRIMARY KEY (`id`),
  KEY `user_activity_user_id_fk` (`user_id`)
) ENGINE=InnoDB AUTO_INCREMENT=26 DEFAULT CHARSET=utf8mb4 COLLATE=utf8mb4_unicode_ci ROW_FORMAT=DYNAMIC;
/*!40101 SET character_set_client = @saved_cs_client */;

--
-- Dumping data for table `user_activity`
--

LOCK TABLES `user_activity` WRITE;
/*!40000 ALTER TABLE `user_activity` DISABLE KEYS */;
INSERT INTO `user_activity` VALUES (1,2,'created','client',3,'{\"first_name\":\"Anita\",\"last_name\":\"Gonzalez\",\"birthdate\":\"1996-01-20\",\"location\":\"Steinhaus\",\"phone\":\"027 828 44 91\",\"email\":\"AnitaNGonzalez@rhyta.com\",\"sex\":\"F\",\"client_message\":null,\"vigilance_level\":null,\"user_id\":2,\"client_status_id\":2}','2026-11-23 11:48:33','127.0.0.1','Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/108.0.0.0 Safari/537.36 Edg/108.0.1462.54'),(2,3,'created','client',4,'{\"first_name\":\"John\",\"last_name\":\"Jackson\",\"birthdate\":\"1953-12-10\",\"location\":\"Kesswil\",\"phone\":\"052 435 34 22\",\"email\":\"JohnJJackson@teleworm.com\",\"sex\":\"M\",\"client_message\":null,\"vigilance_level\":null,\"user_id\":3,\"client_status_id\":2}','2026-11-23 11:48:33','127.0.0.1','Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/108.0.0.0 Safari/537.36 Edg/108.0.1462.54'),(3,NULL,'created','client',6,'{\"first_name\":\"Annie\",\"last_name\":\"Trujillo\",\"birthdate\":\"1954-09-29\",\"location\":\"Aproz\",\"phone\":\"027 879 84 92\",\"email\":\"AnniePTrujillo@rhyta.com\",\"sex\":\"F\",\"client_message\":null,\"vigilance_level\":null,\"user_id\":null,\"client_status_id\":2}','2026-11-23 11:48:33','127.0.0.1','Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/108.0.0.0 Safari/537.36 Edg/108.0.1462.54'),(4,NULL,'created','client',7,'{\"first_name\":\"Frank\",\"last_name\":\"Walker\",\"birthdate\":\"1957-11-05\",\"location\":\"St. Pelagiberg\",\"phone\":\"071 385 64 44\",\"email\":\"FrankGWalker@rhyta.com\",\"sex\":\"M\",\"client_message\":null,\"vigilance_level\":null,\"user_id\":null,\"client_status_id\":2}','2026-11-23 11:48:33','127.0.0.1','Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/108.0.0.0 Safari/537.36 Edg/108.0.1462.54'),(5,2,'created','note',1,'{\"user_id\":2,\"client_id\":1,\"message\":\"Struggling with addiction to drugs.\",\"is_main\":1}','2026-11-24 11:48:33','127.0.0.1','Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/108.0.0.0 Safari/537.36 Edg/108.0.1462.54'),(6,2,'created','note',2,'{\"user_id\":2,\"client_id\":1,\"message\":\"Spoke with Gary today about his struggles with addiction. He expressed feelings of hopelessness and a lack of motivation to seek help. Reminded him of the resources available to him, such as counseling and support groups. Encouraged him to reach out for help and to stay strong in his recovery journey. Scheduled a follow-up call for next week to check in and provide support.\",\"is_main\":0}','2026-11-24 11:48:33','127.0.0.1','Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/108.0.0.0 Safari/537.36 Edg/108.0.1462.54'),(7,1,'created','note',3,'{\"user_id\":1,\"client_id\":2,\"message\":\"Difficulty finding and maintaining employment\",\"is_main\":1}','2026-11-24 11:48:33','127.0.0.1','Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/108.0.0.0 Safari/537.36 Edg/108.0.1462.54'),(8,1,'created','note',4,'{\"user_id\":1,\"client_id\":2,\"message\":\"Had a call with Royce today regarding his ongoing job search. He is feeling discouraged due to a lack of job opportunities and long periods of unemployment. Discussed the importance of tailoring his resume and cover letter to specific job openings, utilizing networking opportunities, and considering alternative job options. Provided resources such as job search websites, workshops, and career counseling services. Scheduled a follow-up call in two weeks to discuss progress and provide further support.\",\"is_main\":0}','2026-11-24 11:48:33','127.0.0.1','Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/108.0.0.0 Safari/537.36 Edg/108.0.1462.54'),(9,1,'created','note',5,'{\"user_id\":1,\"client_id\":2,\"message\":\"Follow-up call with Royce today to check in on his job search progress. Discussed any new job leads and any challenges he has encountered. Provided additional resources such as job fairs, and suggested to focus on online presence on LinkedIn and other professional networks. Encouraged him to not get discouraged and to keep pushing on the job search. Scheduled another follow-up call in two weeks to continue providing support and guidance.\",\"is_main\":0}','2026-11-24 11:48:33','127.0.0.1','Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/108.0.0.0 Safari/537.36 Edg/108.0.1462.54'),(10,1,'created','note',6,'{\"user_id\":1,\"client_id\":2,\"message\":\"Royce has called again and happily announced that he has signed a contract for a great job with lots of opportunities.\",\"is_main\":0}','2026-12-02 11:48:33','127.0.0.1','Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/108.0.0.0 Safari/537.36 Edg/108.0.1462.54'),(11,2,'created','note',7,'{\"user_id\":2,\"client_id\":3,\"message\":\"Anita is a single mother of two children. She is struggling to make ends meet and is behind on rent and utility payments. She is afraid she will lose her home.\",\"is_main\":1}','2026-11-24 11:48:33','127.0.0.1','Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/108.0.0.0 Safari/537.36 Edg/108.0.1462.54'),(12,2,'created','note',8,'{\"user_id\":2,\"client_id\":3,\"message\":\"Had a call with Anita today regarding her financial situation. She is behind on rent and utility payments and is afraid she will lose her home. Discussed the importance of budgeting and managing her finances. Provided resources such as financial counseling services, food banks, and utility assistance programs. Scheduled a follow-up call in a week to discuss progress and provide further support.\",\"is_main\":0}','2026-12-01 11:48:33','127.0.0.1','Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/108.0.0.0 Safari/537.36 Edg/108.0.1462.54'),(13,3,'created','note',9,'{\"user_id\":3,\"client_id\":4,\"message\":\"John is a veteran who is dealing with PTSD. He is experiencing flashbacks, nightmares, and is having a hard time moving on.\",\"is_main\":1}','2026-11-24 11:48:33','127.0.0.1','Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/108.0.0.0 Safari/537.36 Edg/108.0.1462.54'),(14,3,'created','note',10,'{\"user_id\":3,\"client_id\":4,\"message\":\"Had a call with John today regarding his PTSD. Discussed the importance of seeking professional help, such as therapy and counseling, to address these symptoms. Provided resources such as VA facilities and veterans support groups. Reminded them of the benefits available to them as a veteran and encouraged them to utilize these resources to aid in his recovery. Scheduled a follow-up call in two weeks to check in on his progress and provide further support.\",\"is_main\":0}','2026-11-24 11:48:33','127.0.0.1','Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/108.0.0.0 Safari/537.36 Edg/108.0.1462.54'),(15,3,'created','note',11,'{\"user_id\":3,\"client_id\":4,\"message\":\"Follow-up call with John today regarding his PTSD symptoms. During our conversation, he disclosed that he has been having thoughts of suicide. I expressed my concern and emphasized the importance of seeking immediate help. I provided him with the National Suicide Prevention Lifeline and encourage him to call if he is feeling suicidal. I also provided him with additional resources such as crisis hotlines and emergency services. I emphasized the importance of seeking professional help and reminded him that he is not alone in this and there are people who care about him and want to help. I scheduled another follow-up call in two days and urged him to reach out to me or the provided resources if he needs any immediate help.\",\"is_main\":0}','2026-12-01 11:48:33','127.0.0.1','Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/108.0.0.0 Safari/537.36 Edg/108.0.1462.54'),(16,4,'created','note',12,'{\"user_id\":4,\"client_id\":5,\"message\":\"Chara is dealing with the trauma of a past event, a car accident where she lost her loved one. She is struggling to cope with the emotional and psychological impact of the event .\",\"is_main\":1}','2026-11-24 11:48:33','127.0.0.1','Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/108.0.0.0 Safari/537.36 Edg/108.0.1462.54'),(17,4,'created','note',13,'{\"user_id\":4,\"client_id\":5,\"message\":\"Had a call with Chara today regarding her trauma. Discussed the importance of seeking professional help, such as therapy and counseling, to address these symptoms. Provided resources such as crisis hotlines and emergency services. Reminded her that she is not alone in this and there are people who care about her and want to help. Scheduled a follow-up call in two weeks to check in on her progress and provide further support.\",\"is_main\":0}','2026-12-01 11:48:33','127.0.0.1','Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/108.0.0.0 Safari/537.36 Edg/108.0.1462.54'),(18,4,'created','note',14,'{\"user_id\":4,\"client_id\":6,\"message\":\"Annie is struggling to find and access community resources and support for her mental health and well-being. She is experiencing difficulty navigating the complex systems and bureaucracy involved in accessing these resources. She is feeling isolated and unsupported, and is in need of assistance in finding the appropriate resources and support for her needs.\",\"is_main\":1}','2026-11-24 11:48:33','127.0.0.1','Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/108.0.0.0 Safari/537.36 Edg/108.0.1462.54'),(19,4,'created','note',15,'{\"user_id\":4,\"client_id\":6,\"message\":\"During our call today, we found a support group that was a good fit for her needs. She felt more hopeful and we scheduled a follow up call in a week.\",\"is_main\":0}','2026-11-24 11:48:33','127.0.0.1','Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/108.0.0.0 Safari/537.36 Edg/108.0.1462.54'),(20,3,'created','note',16,'{\"user_id\":3,\"client_id\":6,\"message\":\"Had a follow-up call with Annie today and she was very enthusiastic about the support group we found for her. She shared that the group has been a great source of support and validation for her experiences. She also mentioned that she has formed connections with other group members and it has helped her to feel less alone. I encouraged her to continue to attend the group and to make use of the resources provided by the facilitators. We scheduled another follow-up call in a month to check on her progress and to see how she is doing.\",\"is_main\":0}','2026-12-01 11:48:33','127.0.0.1','Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/108.0.0.0 Safari/537.36 Edg/108.0.1462.54'),(21,3,'created','note',17,'{\"user_id\":3,\"client_id\":7,\"message\":\"Frank is currently struggling with a chronic autoimmune disorder. He experiences symptoms such as pain, fatigue, and difficulty performing daily activities. He needs support to manage the illness, understand his condition, and adapt to a new normal. \",\"is_main\":1}','2026-11-24 11:48:33','127.0.0.1','Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/108.0.0.0 Safari/537.36 Edg/108.0.1462.54'),(22,3,'created','note',18,'{\"user_id\":3,\"client_id\":7,\"message\":\"Had a call with Frank today regarding his struggles with his chronic autoimmune disorder. He expressed concerns about managing the symptoms and adjusting to the changes in his life. Discussed the importance of staying informed about his condition and actively managing it with his healthcare team. Provided information on support groups and resources such as financial assistance and home care services. Encouraged him to reach out for emotional and psychological support. Scheduled a follow-up call in two weeks to check in and provide further support.\",\"is_main\":0}','2026-11-24 11:48:33','127.0.0.1','Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/108.0.0.0 Safari/537.36 Edg/108.0.1462.54'),(23,1,'created','note',19,'{\"user_id\":1,\"client_id\":8,\"message\":\"I had a phone call with Kathryn today, who is seeking help with her Borderline Personality Disorder. She reported experiencing intense mood swings, difficulty maintaining stable relationships, and difficulty managing her emotions. She has a history of self-harm and has attempted suicide in the past. During the call, Kathryn expressed a willingness to seek treatment and work on managing her symptoms. I have referred her to a therapist who specializes in Borderline Personality Disorder and provided her with information on local support groups for individuals with BPD. I also discussed safety planning with her and emphasized the importance of reaching out for help during times of crisis. She me asked for a list of therapists in her region. I will email it as soon as I have it.\",\"is_main\":0}','2026-12-01 11:48:33','127.0.0.1','Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/108.0.0.0 Safari/537.36 Edg/108.0.1462.54'),(24,3,'created','note',20,'{\"user_id\":3,\"client_id\":9,\"message\":\"Estella is dealing with domestic violence and abuse.\",\"is_main\":1}','2026-11-24 11:48:33','127.0.0.1','Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/108.0.0.0 Safari/537.36 Edg/108.0.1462.54'),(25,3,'created','note',21,'{\"user_id\":3,\"client_id\":9,\"message\":\"I had a phone call with Estella today who expressed feeling unsafe and in need urgent help to leave the situation and find a safe place to live.\\n\\nDuring the call, we discussed a plan for her to leave the situation safely and confidentially . We also talked about the importance of creating a safety plan for her and her children. I advised her to pack a bag with essentials before leaving the abuser. We also discussed the importance of notifying trusted friends and family of her situation and the need to reach out to them for assistance.\\n\\nWe have scheduled a follow - up call for next week to check on her. I have also connected her with an advocate who specializes in domestic violence cases to provide her with emotional support and guidance throughout the process.\"}','2026-12-01 11:48:33','127.0.0.1','Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/108.0.0.0 Safari/537.36 Edg/108.0.1462.54');
/*!40000 ALTER TABLE `user_activity` ENABLE KEYS */;
UNLOCK TABLES;

--
-- Table structure for table `user_filter_setting`
--

DROP TABLE IF EXISTS `user_filter_setting`;
/*!40101 SET @saved_cs_client     = @@character_set_client */;
/*!50503 SET character_set_client = utf8mb4 */;
CREATE TABLE `user_filter_setting` (
  `user_id` int NOT NULL,
  `filter_id` varchar(100) CHARACTER SET latin1 COLLATE latin1_swedish_ci NOT NULL,
  `module` varchar(100) CHARACTER SET utf8mb4 COLLATE utf8mb4_general_ci NOT NULL,
  PRIMARY KEY (`user_id`,`filter_id`,`module`)
) ENGINE=InnoDB DEFAULT CHARSET=utf8mb4 COLLATE=utf8mb4_general_ci ROW_FORMAT=DYNAMIC;
/*!40101 SET character_set_client = @saved_cs_client */;

--
-- Dumping data for table `user_filter_setting`
--

LOCK TABLES `user_filter_setting` WRITE;
/*!40000 ALTER TABLE `user_filter_setting` DISABLE KEYS */;
INSERT INTO `user_filter_setting` VALUES (1,'assigned-to-me-panel','dashboard-panel'),(1,'new-notes-panel','dashboard-panel'),(1,'recently-assigned-panel','dashboard-panel'),(1,'unassigned-panel','dashboard-panel');
/*!40000 ALTER TABLE `user_filter_setting` ENABLE KEYS */;
UNLOCK TABLES;

--
-- Table structure for table `user_role`
--

DROP TABLE IF EXISTS `user_role`;
/*!40101 SET @saved_cs_client     = @@character_set_client */;
/*!50503 SET character_set_client = utf8mb4 */;
CREATE TABLE `user_role` (
  `id` int NOT NULL AUTO_INCREMENT,
  `name` varchar(30) CHARACTER SET utf8mb4 COLLATE utf8mb4_general_ci NOT NULL,
  `hierarchy` int DEFAULT NULL,
  PRIMARY KEY (`id`)
) ENGINE=InnoDB AUTO_INCREMENT=5 DEFAULT CHARSET=utf8mb4 COLLATE=utf8mb4_general_ci ROW_FORMAT=DYNAMIC;
/*!40101 SET character_set_client = @saved_cs_client */;

--
-- Dumping data for table `user_role`
--

LOCK TABLES `user_role` WRITE;
/*!40000 ALTER TABLE `user_role` DISABLE KEYS */;
INSERT INTO `user_role` VALUES (1,'admin',1),(2,'managing_advisor',2),(3,'advisor',3),(4,'newcomer',4);
/*!40000 ALTER TABLE `user_role` ENABLE KEYS */;
UNLOCK TABLES;

--
-- Table structure for table `user_verification`
--

DROP TABLE IF EXISTS `user_verification`;
/*!40101 SET @saved_cs_client     = @@character_set_client */;
/*!50503 SET character_set_client = utf8mb4 */;
CREATE TABLE `user_verification` (
  `id` int NOT NULL AUTO_INCREMENT,
  `user_id` int NOT NULL,
  `token` varchar(300) CHARACTER SET utf8mb4 COLLATE utf8mb4_unicode_ci NOT NULL,
  `expires_at` bigint NOT NULL,
  `used_at` datetime DEFAULT NULL,
  `created_at` datetime DEFAULT CURRENT_TIMESTAMP,
  `deleted_at` datetime DEFAULT NULL,
  PRIMARY KEY (`id`),
  KEY `FK__user_table` (`user_id`)
) ENGINE=InnoDB DEFAULT CHARSET=utf8mb4 COLLATE=utf8mb4_unicode_ci ROW_FORMAT=DYNAMIC;
/*!40101 SET character_set_client = @saved_cs_client */;

--
-- Dumping data for table `user_verification`
--

LOCK TABLES `user_verification` WRITE;
/*!40000 ALTER TABLE `user_verification` DISABLE KEYS */;
/*!40000 ALTER TABLE `user_verification` ENABLE KEYS */;
UNLOCK TABLES;
/*!40103 SET TIME_ZONE=@OLD_TIME_ZONE */;

/*!40101 SET SQL_MODE=@OLD_SQL_MODE */;
/*!40014 SET FOREIGN_KEY_CHECKS=@OLD_FOREIGN_KEY_CHECKS */;
/*!40014 SET UNIQUE_CHECKS=@OLD_UNIQUE_CHECKS */;
/*!40101 SET CHARACTER_SET_CLIENT=@OLD_CHARACTER_SET_CLIENT */;
/*!40101 SET CHARACTER_SET_RESULTS=@OLD_CHARACTER_SET_RESULTS */;
/*!40101 SET COLLATION_CONNECTION=@OLD_COLLATION_CONNECTION */;
/*!40111 SET SQL_NOTES=@OLD_SQL_NOTES */;

-- Dump completed
