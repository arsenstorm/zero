import { createFileRoute } from "@tanstack/react-router";
import { NewTask } from "../components/new-task";

export const Route = createFileRoute("/new")({ component: NewTask });
