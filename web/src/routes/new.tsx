import { createFileRoute } from "@tanstack/react-router";
import { NewTask } from "../components/NewTask";

export const Route = createFileRoute("/new")({ component: NewTask });
